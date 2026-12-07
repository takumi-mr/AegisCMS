use aegis_core::{AegisError, PageRenderContext, Result};
use minijinja::Environment;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::builtins::*;
use crate::manifest::{ThemeInfo, ThemeManifest};

/// 描画の失敗の詳細（テーマ開発用）。どのテンプレートの何行目かを含む
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RenderDiagnostic {
    /// 原因（minijinja のエラーの種類・詳細と、その元のエラー）
    pub message: String,
    /// エラーが起きたテンプレート（`extends`・`include` の先のこともある）
    pub template: Option<String>,
    /// 1 始まりの行番号
    pub line: Option<usize>,
}

/// テンプレート内で定義されているブロックの情報
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlockInfo {
    /// ブロック名（`{% block <name> %}`）
    pub name: String,
    /// 定義されているテンプレート（例: `index.html`, `base.html`）
    pub template: String,
    /// 1 始まりの行番号
    pub line: usize,
}

impl RenderDiagnostic {
    fn from_error(err: &minijinja::Error) -> Self {
        let mut message = err.to_string();
        // `include`・`extends` 先のエラーは外側のエラーに包まれるので、一番内側の場所を採る
        let (mut template, mut line) = (err.name().map(str::to_string), err.line());
        let mut source = std::error::Error::source(err);
        while let Some(cause) = source {
            message.push_str(&format!(
                "
caused by: {cause}"
            ));
            if let Some(inner) = cause.downcast_ref::<minijinja::Error>() {
                if inner.line().is_some() {
                    template = inner.name().map(str::to_string);
                    line = inner.line();
                }
            }
            source = cause.source();
        }
        Self {
            message,
            template,
            line,
        }
    }
}

/// テンプレートのグローバル変数の元になる設定
/// 宣言的クエリの結果（クエリ名 → 結果）の入れ物。サーバーが最新の一式を差し替え、テンプレートは
/// グローバル変数 `queries` として読む（docs/queries.md）。環境を作り直さなくても差し替えが見える
pub type QueriesHandle = aegis_core::QueriesSnapshot;

/// 空の入れ物
pub fn new_queries_handle() -> QueriesHandle {
    aegis_core::new_queries_snapshot()
}

/// テンプレートの `queries.<name>`。名前の無いクエリは未定義になる
#[derive(Debug)]
struct QueriesObject {
    handle: QueriesHandle,
    /// 公開 URL の言語の接頭辞（空は原文の言語）。その言語の結果があればそれを返す
    locale: String,
}

impl minijinja::value::Object for QueriesObject {
    fn get_value(self: &Arc<Self>, key: &minijinja::Value) -> Option<minijinja::Value> {
        let name = key.as_str()?;
        let snapshot = self.handle.read().ok()?.clone();
        aegis_core::query_result(&snapshot, name, &self.locale)
            .map(|v| minijinja::Value::from(minijinja::value::Serde(v)))
    }
}

struct Globals {
    queries: QueriesHandle,
    base_path: String,
    articles_path: String,
    admin_url: Option<String>,
    show_powered_by: bool,
    locale: String,
    /// 公開 URL の言語の接頭辞（`en`。原文の言語は空）。`base_path` と `locale` に反映する
    url_locale: String,
    /// アクティブなテーマの文言（`locales/`）。`t()` が組み込みの文言より先に探す
    theme_messages: Arc<crate::messages::ThemeMessages>,
}

struct ThemeEngineInner {
    /// 宣言的クエリの結果（グローバル変数 `queries`）
    queries: QueriesHandle,
    active_theme: String,
    /// アクティブなテーマが `theme.json` の `csp` で宣言した、CSP に足すホスト（切り替えるときに読み直す）
    active_csp: crate::manifest::ThemeCsp,
    theme_templates_dir: Option<PathBuf>,
    dynamic_templates: HashMap<String, String>,
    base_path: String,
    /// 記事一覧の URL のパス（`base_path` を除く。グローバル変数 `articles_url` は `base_path` 込み）
    articles_path: String,
    /// 公開ページから Admin Studio へのリンク（グローバル変数 `admin_url`。空ならリンクを出さない）。
    /// `None` なら `{base_path}/admin/`
    admin_url: Option<String>,
    /// フッターに「Powered by」の表記を出すか（`[theme].show_powered_by`）
    show_powered_by: bool,
    /// 組み込みテンプレートの言語（`[theme].locale`）
    locale: String,
    /// テンプレートをリクエストごとに読み直す（`[theme].reload_templates`、テーマ開発用）
    reload_templates: bool,
    /// コンパイル済みテンプレートを保持する環境。テーマ・テンプレート・ベースパスの変更で破棄する
    /// 言語の接頭辞（空は原文の言語）ごとの環境。接頭辞の言語は `base_path` に入る
    environments: HashMap<String, Arc<Environment<'static>>>,
}

#[derive(Clone)]
pub struct ThemeEngine {
    /// テーマのインストール先（アップロード・ストアで入れたもの。書き込むのはここだけ）
    themes_dir: PathBuf,
    /// 同梱のテーマ（`[paths].bundled_themes_dir`。読み取り専用）。同じ ID は `themes_dir` を優先する
    bundled_dir: Option<PathBuf>,
    inner: Arc<RwLock<ThemeEngineInner>>,
}

/// テーマ ID のディレクトリ。`themes_dir` → `bundled_dir` の順に探し、どちらにも無ければ `themes_dir` の下
fn resolve_theme_dir(themes_dir: &Path, bundled_dir: Option<&Path>, theme_id: &str) -> PathBuf {
    let installed = themes_dir.join(theme_id);
    if installed.exists() {
        return installed;
    }
    match bundled_dir.map(|dir| dir.join(theme_id)) {
        Some(bundled) if bundled.exists() => bundled,
        _ => installed,
    }
}

impl ThemeEngine {
    pub fn new(themes_dir: &Path, active_theme: &str) -> Self {
        Self::with_dirs(themes_dir, None, active_theme)
    }

    /// インストール先（`themes_dir`）と同梱のテーマ（`bundled_dir`）の両方から探すエンジン
    pub fn with_dirs(themes_dir: &Path, bundled_dir: Option<&Path>, active_theme: &str) -> Self {
        let active = active_theme.to_string();
        let active_dir = resolve_theme_dir(themes_dir, bundled_dir, &active);
        let theme_dir = active_dir.join("templates");
        let theme_templates_dir = if theme_dir.exists() {
            Some(theme_dir)
        } else {
            None
        };

        Self {
            themes_dir: themes_dir.to_path_buf(),
            bundled_dir: bundled_dir.map(Path::to_path_buf),
            inner: Arc::new(RwLock::new(ThemeEngineInner {
                queries: new_queries_handle(),
                active_csp: load_theme_csp(&active_dir),
                active_theme: active,
                theme_templates_dir,
                dynamic_templates: HashMap::new(),
                base_path: String::new(),
                articles_path: "/articles".to_string(),
                admin_url: None,
                show_powered_by: true,
                locale: "en".to_string(),
                reload_templates: false,
                environments: HashMap::new(),
            })),
        }
    }

    /// サイトを公開するパス（`[server].base_path` の正規化済みの値、例: `/cms`）。
    /// テンプレートからはグローバル変数 `base_path` として `{{ base_path }}/articles/...` のように使う
    pub fn with_base_path(self, base_path: &str) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.base_path = base_path.to_string();
            inner.environments.clear();
        }
        self
    }

    /// 記事一覧の URL のパス（記事のスキーマの `public_path`。既定は `/articles`）。
    /// テンプレートからはグローバル変数 `articles_url`（`base_path` 込み）として `{{ articles_url }}` のように使う。
    /// 記事ごとのリンクは `{{ item.fields.url }}` を使う
    pub fn with_articles_path(self, articles_path: &str) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.articles_path = articles_path.to_string();
            inner.environments.clear();
        }
        self
    }

    /// 宣言的クエリの結果の入れ物（グローバル変数 `queries`。テンプレートでは `queries.<name>`）。
    /// 指定しなければ空で、どの名前も未定義になる
    pub fn with_queries(self, queries: QueriesHandle) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.queries = queries;
            inner.environments.clear();
        }
        self
    }

    /// 公開ページから Admin Studio へのリンクの URL（`base_path` 込み）。空文字なら出さない。
    /// テンプレートからはグローバル変数 `admin_url` として `{% if admin_url %}<a href="{{ admin_url }}">...{% endif %}` のように使う。
    /// 指定しなければ `{base_path}/admin/`
    pub fn with_admin_url(self, url: &str) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.admin_url = Some(url.to_string());
            inner.environments.clear();
        }
        self
    }

    /// フッターに「Powered by AegisCMS」を出すか（`[theme].show_powered_by`、既定は `true`）。
    /// テンプレートからはグローバル変数 `show_powered_by` として `{% if show_powered_by %}` のように使う
    pub fn with_powered_by(self, show: bool) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.show_powered_by = show;
            inner.environments.clear();
        }
        self
    }

    /// 組み込みテンプレートの言語（`[theme].locale`、`en` / `ja`。知らない値は `en`）。
    /// テンプレートからはグローバル変数 `locale`（`<html lang="{{ locale }}">`）と、組み込みの文言を返す
    /// 関数 `t("キー", n=件数, 名前=値)` として使う
    pub fn with_locale(self, locale: &str) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.locale = if crate::messages::is_supported(locale) {
                locale.to_string()
            } else {
                "en".to_string()
            };
            inner.environments.clear();
        }
        self
    }

    /// `true` でテンプレートを描画のたびに読み直す（`[theme].reload_templates`）。
    /// 既定ではコンパイル済みのテンプレートを再利用し、テーマの切り替えやテンプレートの登録時だけ読み直す
    pub fn with_template_reload(self, reload: bool) -> Self {
        {
            let mut inner = self.inner.write().unwrap();
            inner.reload_templates = reload;
            inner.environments.clear();
        }
        self
    }

    /// テーマのインストール先（アップロード・ストアで入れる場所）
    pub fn themes_dir(&self) -> &Path {
        &self.themes_dir
    }

    /// 同梱のテーマの場所（`[paths].bundled_themes_dir`。無ければ `None`）
    pub fn bundled_dir(&self) -> Option<&Path> {
        self.bundled_dir.as_deref()
    }

    /// テーマ ID のディレクトリ（インストール先 → 同梱の順に探す。どちらにも無ければインストール先の下）
    pub fn theme_dir(&self, theme_id: &str) -> PathBuf {
        resolve_theme_dir(&self.themes_dir, self.bundled_dir.as_deref(), theme_id)
    }

    /// 現在アクティブなテーマ識別子を取得
    pub fn active_theme(&self) -> String {
        self.inner.read().unwrap().active_theme.clone()
    }

    /// アクティブなテーマが `theme.json` の `csp` で宣言したホスト（公開ページの CSP に足す。
    /// 読み直さずに、切り替えたときに覚えた値を返す）
    pub fn active_csp(&self) -> crate::manifest::ThemeCsp {
        self.inner.read().unwrap().active_csp.clone()
    }

    /// 現在の言語（`en` / `ja` など）を取得
    pub fn locale(&self) -> String {
        self.inner.read().unwrap().locale.clone()
    }

    /// アクティブなテーマを動的に切り替える
    pub fn set_active_theme(&self, theme_id: &str) -> Result<()> {
        let target_id = theme_id.trim();
        if target_id.is_empty() {
            return Err(AegisError::Theme("Theme ID cannot be empty".to_string()));
        }

        // テーマディレクトリまたは組み込みデフォルトテーマの存在確認
        let target_dir = self.theme_dir(target_id);
        if !target_dir.exists() && target_id != "default" {
            return Err(AegisError::Theme(format!(
                "Theme '{}' not found in themes directory: {}",
                target_id,
                self.themes_dir.display()
            )));
        }

        let templates_dir = target_dir.join("templates");
        let theme_templates_dir = if templates_dir.exists() {
            Some(templates_dir)
        } else {
            None
        };

        let active_csp = load_theme_csp(&target_dir);
        let mut inner = self.inner.write().unwrap();
        inner.active_theme = target_id.to_string();
        inner.active_csp = active_csp;
        inner.theme_templates_dir = theme_templates_dir;
        inner.environments.clear();

        tracing::info!("AegisCMS active theme switched to '{}'", target_id);
        Ok(())
    }

    /// インストールされているテーマ一覧を取得
    pub fn list_installed_themes(&self) -> Vec<ThemeInfo> {
        let active = self.active_theme();
        let mut themes = Vec::new();
        let mut found_ids = std::collections::HashSet::new();

        // 1. インストール先 → 同梱の順にディレクトリを走査する（同じフォルダ名はインストール先を優先）
        let mut seen_folders = std::collections::HashSet::new();
        let dirs = std::iter::once(self.themes_dir.as_path()).chain(self.bundled_dir.as_deref());
        for themes_dir in dirs {
            if let Ok(entries) = std::fs::read_dir(themes_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        if let Some(folder_name) = path.file_name().and_then(|s| s.to_str()) {
                            // 隠しフォルダは無視
                            if folder_name.starts_with('.') {
                                continue;
                            }
                            if !seen_folders.insert(folder_name.to_string()) {
                                continue;
                            }

                            let manifest = ThemeManifest::load_from_dir(&path)
                                .unwrap_or_else(|| ThemeManifest::fallback_from_id(folder_name));

                            let has_templates = path.join("templates").exists();
                            let has_assets = path.join("assets").exists();

                            // プレビュー画像ファイルの存在確認
                            let preview_url = self
                                .find_preview_image(&path, &manifest)
                                .map(|_| format!("/themes/{}/preview", manifest.id));

                            found_ids.insert(manifest.id.clone());
                            themes.push(ThemeInfo {
                                is_active: manifest.id == active,
                                manifest,
                                has_templates,
                                has_assets,
                                preview_url,
                            });
                        }
                    }
                }
            }
        }

        // 2. 組み込みの default テーマがファイルシステムに存在しない場合でも必ず一覧に含める
        if !found_ids.contains("default") {
            let default_manifest = ThemeManifest {
                id: "default".to_string(),
                name: "Aegis Dark Core (Built-in)".to_string(),
                version: "1.0.0".to_string(),
                description: "Built-in default theme with sleek dark styling and indigo gradients."
                    .to_string(),
                author: crate::manifest::ThemeAuthor::Simple("AegisCMS Core".to_string()),
                license: Some("MIT".to_string()),
                preview_image: None,
                tags: vec![
                    "dark".to_string(),
                    "builtin".to_string(),
                    "minimal".to_string(),
                ],
                homepage: Some("https://github.com/takumi-mr/AegisCMS".to_string()),
                repository: None,
                min_aegis_version: None,
                csp: None,
            };

            themes.push(ThemeInfo {
                is_active: active == "default",
                manifest: default_manifest,
                has_templates: false,
                has_assets: false,
                preview_url: None,
            });
        }

        // アクティブなテーマを先頭、それ以外は ID 昇順でソート
        themes.sort_by(|a, b| {
            if a.is_active {
                std::cmp::Ordering::Less
            } else if b.is_active {
                std::cmp::Ordering::Greater
            } else {
                a.manifest.name.cmp(&b.manifest.name)
            }
        });

        themes
    }

    /// 特定テーマの情報を取得
    pub fn get_theme_info(&self, theme_id: &str) -> Option<ThemeInfo> {
        self.list_installed_themes()
            .into_iter()
            .find(|t| t.manifest.id == theme_id)
    }

    /// 現在アクティブなテーマのアセットディレクトリパス
    pub fn active_assets_dir(&self) -> Option<PathBuf> {
        let active = self.active_theme();
        self.theme_assets_dir(&active)
    }

    /// 指定されたテーマのアセットディレクトリパス
    pub fn theme_assets_dir(&self, theme_id: &str) -> Option<PathBuf> {
        let dir = self.theme_dir(theme_id).join("assets");
        if dir.exists() {
            Some(dir)
        } else {
            None
        }
    }

    /// テーマのプレビュー画像パスを取得
    pub fn theme_preview_file(&self, theme_id: &str) -> Option<PathBuf> {
        let theme_dir = self.theme_dir(theme_id);
        if !theme_dir.exists() {
            return None;
        }

        let manifest = ThemeManifest::load_from_dir(&theme_dir);
        if let Some(m) = manifest {
            self.find_preview_image(&theme_dir, &m)
        } else {
            self.find_preview_image(&theme_dir, &ThemeManifest::fallback_from_id(theme_id))
        }
    }

    fn find_preview_image(&self, theme_dir: &Path, manifest: &ThemeManifest) -> Option<PathBuf> {
        // 1. マニフェストで指定された画像
        if let Some(ref img) = manifest.preview_image {
            let p = theme_dir.join(img);
            if p.exists() {
                return Some(p);
            }
        }

        // 2. よくあるプレビュー画像ファイル名の探索
        for candidate in ["preview.svg", "preview.png", "preview.webp", "preview.jpg"] {
            let p = theme_dir.join(candidate);
            if p.exists() {
                return Some(p);
            }
        }

        None
    }

    /// 将来のマーケットプレイスからの導入を見据えたテーマパッケージの検証
    pub fn validate_theme_package(&self, theme_dir: &Path) -> Result<ThemeManifest> {
        self.validate_theme_package_with_policy(theme_dir, None, false)
    }

    /// 署名検証およびポリシーを指定したテーマパッケージの検証
    pub fn validate_theme_package_with_policy(
        &self,
        theme_dir: &Path,
        trusted_keys: Option<&[String]>,
        require_signature: bool,
    ) -> Result<ThemeManifest> {
        if !theme_dir.is_dir() {
            return Err(AegisError::Theme(format!(
                "Path is not a directory: {}",
                theme_dir.display()
            )));
        }

        let manifest_path = theme_dir.join("theme.json");
        if !manifest_path.exists() {
            return Err(AegisError::Theme(
                "Missing required 'theme.json' manifest in theme package".to_string(),
            ));
        }

        let manifest = ThemeManifest::load_from_dir(theme_dir).ok_or_else(|| {
            AegisError::Theme("Failed to parse valid 'theme.json' manifest".to_string())
        })?;

        if manifest.id.trim().is_empty() {
            return Err(AegisError::Theme(
                "Theme manifest id cannot be empty".to_string(),
            ));
        }

        let templates_dir = theme_dir.join("templates");
        if !templates_dir.exists() {
            return Err(AegisError::Theme(
                "Theme package must contain a 'templates/' directory".to_string(),
            ));
        }

        let base_tpl = templates_dir.join("base.html");
        if !base_tpl.exists() {
            return Err(AegisError::Theme(
                "Theme package templates must include 'base.html'".to_string(),
            ));
        }

        // min_aegis_version の検証
        if let Some(ref min_ver) = manifest.min_aegis_version {
            aegis_core::check_min_aegis_version(min_ver)?;
        }

        // テーマの文言（`locales/<言語>.json`）
        crate::messages::validate_locales_dir(theme_dir).map_err(AegisError::Theme)?;

        // CSP のホストの宣言（ホスト名だけ）
        if let Some(csp) = &manifest.csp {
            csp.validate()
                .map_err(|e| AegisError::Theme(format!("theme.json: {e}")))?;
        }

        // 署名検証
        aegis_core::verify_package_signature(theme_dir, trusted_keys, require_signature)?;

        Ok(manifest)
    }

    /// プラグインや実行時設定から動的テンプレートを登録・上書きする
    pub fn register_template(&self, name: &str, content: &str) {
        let mut inner = self.inner.write().unwrap();
        inner
            .dynamic_templates
            .insert(name.to_string(), content.to_string());
        inner.environments.clear();
    }

    /// 登録済みの動的テンプレートを削除する
    pub fn unregister_template(&self, name: &str) {
        let mut inner = self.inner.write().unwrap();
        inner.dynamic_templates.remove(name);
        inner.environments.clear();
    }

    /// この名前のテンプレートがあるか（テーマのもの、組み込み、登録済みの動的なもの）
    pub fn has_template(&self, template_name: &str) -> bool {
        self.environment().get_template(template_name).is_ok()
    }

    /// テンプレートと PageRenderContext から HTML を描画する
    pub fn render(&self, template_name: &str, ctx: &PageRenderContext) -> Result<String> {
        self.render_in("", template_name, ctx)
    }

    /// `render` を、言語の接頭辞 `url_locale`（`en`。原文の言語は空）の公開ページとして描画する。
    /// テンプレートの `base_path` と `articles_url` に接頭辞が入り、`locale` がその言語になる
    pub fn render_in(
        &self,
        url_locale: &str,
        template_name: &str,
        ctx: &PageRenderContext,
    ) -> Result<String> {
        let env = self.environment_in(url_locale);

        let template = env.get_template(template_name).map_err(|e| {
            AegisError::Theme(format!("Template error for '{}': {}", template_name, e))
        })?;

        let value = minijinja::Value::from(minijinja::value::Serde(ctx));
        let rendered = template.render(value).map_err(|e| {
            AegisError::Theme(format!(
                "Failed to render template '{}': {}",
                template_name, e
            ))
        })?;

        Ok(with_static_styles(rendered))
    }

    /// `render` と同じ描画で、失敗したときにテンプレート名と行番号を返す（テーマ開発用）
    pub fn render_diagnosed(
        &self,
        template_name: &str,
        ctx: &PageRenderContext,
    ) -> std::result::Result<String, RenderDiagnostic> {
        let env = self.environment();
        let template = env
            .get_template(template_name)
            .map_err(|e| RenderDiagnostic::from_error(&e))?;
        let value = minijinja::Value::from(minijinja::value::Serde(ctx));
        template
            .render(value)
            .map_err(|e| RenderDiagnostic::from_error(&e))
    }

    /// 特定のブロックのみを描画し、失敗したときにテンプレート名と行番号を返す（テーマ開発用）
    pub fn render_block_diagnosed(
        &self,
        template_name: &str,
        block_name: &str,
        ctx: &PageRenderContext,
    ) -> std::result::Result<String, RenderDiagnostic> {
        let env = self.environment();
        let template = env
            .get_template(template_name)
            .map_err(|e| RenderDiagnostic::from_error(&e))?;
        let value = minijinja::Value::from(minijinja::value::Serde(ctx));
        let mut captured = template
            .render_captured(value)
            .map_err(|e| RenderDiagnostic::from_error(&e))?;
        captured
            .with_state_mut(|state| state.render_block(block_name))
            .map_err(|e| RenderDiagnostic::from_error(&e))
    }

    /// テンプレートのソースコードを取得する（動的登録 → テーマディレクトリ → 組み込み）
    pub fn template_source(&self, name: &str) -> Option<String> {
        let inner = self.inner.read().unwrap();
        if let Some(content) = inner.dynamic_templates.get(name) {
            return Some(content.clone());
        }
        if let Some(ref dir) = inner.theme_templates_dir {
            let file_path = dir.join(name);
            if file_path.exists() {
                if let Ok(content) = std::fs::read_to_string(&file_path) {
                    return Some(content);
                }
            }
        }
        match name {
            "base.html" => Some(BASE_TEMPLATE.to_string()),
            "index.html" => Some(INDEX_TEMPLATE.to_string()),
            "front.html" => Some(FRONT_TEMPLATE.to_string()),
            "category.html" => Some(CATEGORY_TEMPLATE.to_string()),
            "tag.html" => Some(TAG_TEMPLATE.to_string()),
            "tags.html" => Some(TAGS_TEMPLATE.to_string()),
            "search.html" => Some(SEARCH_TEMPLATE.to_string()),
            "contact.html" => Some(CONTACT_TEMPLATE.to_string()),
            "consent.html" => Some(CONSENT_TEMPLATE.to_string()),
            "notices.html" => Some(NOTICES_TEMPLATE.to_string()),
            "article.html" => Some(ARTICLE_TEMPLATE.to_string()),
            "page.html" => Some(PAGE_TEMPLATE.to_string()),
            "404.html" => Some(NOT_FOUND_TEMPLATE.to_string()),
            "maintenance.html" => Some(MAINTENANCE_TEMPLATE.to_string()),
            "blank.html" => Some(BLANK_TEMPLATE.to_string()),
            "products.html" => Some(PRODUCTS_TEMPLATE.to_string()),
            "product.html" => Some(PRODUCT_TEMPLATE.to_string()),
            "cart.html" => Some(CART_TEMPLATE.to_string()),
            "order.html" => Some(ORDER_TEMPLATE.to_string()),
            "account.html" => Some(ACCOUNT_TEMPLATE.to_string()),
            "forum_index.html" => Some(FORUM_INDEX_TEMPLATE.to_string()),
            "forum_category.html" => Some(FORUM_CATEGORY_TEMPLATE.to_string()),
            "forum_thread.html" => Some(FORUM_THREAD_TEMPLATE.to_string()),
            _ => None,
        }
    }

    /// テンプレートおよびその継承元（`extends`）で定義されているブロックの一覧を返す
    pub fn template_blocks(&self, template_name: &str) -> Vec<BlockInfo> {
        let mut visited = std::collections::HashSet::new();
        let mut blocks = Vec::new();
        self.collect_blocks(template_name, &mut visited, &mut blocks);
        blocks
    }

    fn collect_blocks(
        &self,
        template_name: &str,
        visited: &mut std::collections::HashSet<String>,
        out: &mut Vec<BlockInfo>,
    ) {
        if !visited.insert(template_name.to_string()) {
            return;
        }
        let Some(source) = self.template_source(template_name) else {
            return;
        };

        let mut parent = None;
        for (line_idx, line) in source.lines().enumerate() {
            let line_num = line_idx + 1;
            if parent.is_none() {
                if let Some(p) = extract_extends_target(line) {
                    parent = Some(p);
                }
            }
            for block_name in extract_block_names(line) {
                if !out.iter().any(|b| b.name == block_name) {
                    out.push(BlockInfo {
                        name: block_name,
                        template: template_name.to_string(),
                        line: line_num,
                    });
                }
            }
        }

        if let Some(parent_name) = parent {
            self.collect_blocks(&parent_name, visited, out);
        }
    }

    /// 描画に使う環境（キャッシュがあれば再利用し、無ければ作ってキャッシュする）
    fn environment(&self) -> Arc<Environment<'static>> {
        self.environment_in("")
    }

    /// 言語の接頭辞 `url_locale` の公開ページ用の環境（空なら原文の言語）
    fn environment_in(&self, url_locale: &str) -> Arc<Environment<'static>> {
        if let Some(env) = self.inner.read().unwrap().environments.get(url_locale) {
            return env.clone();
        }
        let mut inner = self.inner.write().unwrap();
        if let Some(env) = inner.environments.get(url_locale) {
            return env.clone();
        }
        let env = Arc::new(Self::build_environment(
            inner.dynamic_templates.clone(),
            inner.theme_templates_dir.clone(),
            Globals {
                queries: inner.queries.clone(),
                base_path: inner.base_path.clone(),
                articles_path: inner.articles_path.clone(),
                admin_url: inner.admin_url.clone(),
                show_powered_by: inner.show_powered_by,
                locale: inner.locale.clone(),
                url_locale: url_locale.to_string(),
                // `templates/` の親がテーマのディレクトリ。組み込みのテーマには文言のファイルが無い
                theme_messages: Arc::new(
                    inner
                        .theme_templates_dir
                        .as_deref()
                        .and_then(Path::parent)
                        .map(|dir| {
                            let messages_locale = if crate::messages::is_supported(url_locale) {
                                url_locale
                            } else {
                                inner.locale.as_str()
                            };
                            crate::messages::ThemeMessages::load(dir, messages_locale)
                        })
                        .unwrap_or_default(),
                ),
            },
        ));
        if !inner.reload_templates {
            inner
                .environments
                .insert(url_locale.to_string(), env.clone());
        }
        env
    }

    /// フィルター・グローバル変数・テンプレートの探索順（動的登録 → テーマ → 組み込み）を設定した環境。
    /// 読み込んだテンプレートは環境の中でコンパイル済みのままキャッシュされる
    fn build_environment(
        dynamic_templates: HashMap<String, String>,
        fs_dir: Option<PathBuf>,
        globals: Globals,
    ) -> Environment<'static> {
        let Globals {
            queries,
            base_path,
            articles_path,
            admin_url,
            show_powered_by,
            locale: site_locale,
            url_locale,
            theme_messages,
        } = globals;
        // 言語の接頭辞の付いた公開ページ: 内部のリンクは `{base_path}/{言語}/...` になる。管理画面へのリンクと
        // 文言の言語は、接頭辞に依らない（文言は、その言語の文言があれば、その言語）
        let site_base_path = base_path.clone();
        let base_path = if url_locale.is_empty() {
            base_path
        } else {
            format!("{}/{}", base_path, url_locale)
        };
        let locale = if !url_locale.is_empty() && crate::messages::is_supported(&url_locale) {
            url_locale.clone()
        } else {
            site_locale
        };
        let mut env = Environment::new();

        env.add_filter("date_short", |val: minijinja::Value| -> String {
            match val.as_str() {
                Some(s) => s.get(..10).unwrap_or(s).to_string(),
                None => String::new(),
            }
        });

        // RFC 3339 → `2026-10-25 23:41`（UTC のまま、分まで）
        env.add_filter("datetime_short", |val: minijinja::Value| -> String {
            match val.as_str() {
                Some(s) => s.get(..16).unwrap_or(s).replacen('T', " ", 1),
                None => String::new(),
            }
        });

        env.add_filter(
            "truncate",
            |val: minijinja::Value,
             limit: Option<usize>,
             _killwords: Option<bool>,
             end: Option<&str>|
             -> String {
                let s = val.as_str().unwrap_or("");
                let lim = limit.unwrap_or(255);
                let suffix = end.unwrap_or("...");
                if s.chars().count() > lim {
                    let mut res: String = s.chars().take(lim).collect();
                    res.push_str(suffix);
                    res
                } else {
                    s.to_string()
                }
            },
        );

        // 最小単位の整数の金額を通貨の表記にする（`{{ fields.price | money("jpy") }}` → `¥1,200`）
        env.add_filter(
            "money",
            |val: minijinja::Value, currency: Option<&str>| -> String {
                let currency = currency.unwrap_or("jpy");
                match i64::try_from(val.clone()) {
                    Ok(amount) => aegis_core::format_money(amount, currency),
                    // カスタムフィールドは文字列で返ることもある
                    Err(_) => match val.as_str().and_then(|s| s.trim().parse::<i64>().ok()) {
                        Some(amount) => aegis_core::format_money(amount, currency),
                        None => String::new(),
                    },
                }
            },
        );

        // `[server].base_path` の正規化済みの値（URL で安全な文字のみ）なので自動エスケープ（`/` → `&#x2f;`）しない
        // `base_path` と `[server].admin_path` の検証済みの値から作る URL（URL で安全な文字のみ）
        let admin_url = admin_url.unwrap_or_else(|| format!("{}/admin/", site_base_path));
        env.add_global(
            "queries",
            minijinja::Value::from_object(QueriesObject {
                handle: queries,
                locale: url_locale.clone(),
            }),
        );
        // `base_path` と記事のスキーマの `public_path`（検証済み。URL で安全な文字のみ）から作る
        env.add_global(
            "articles_url",
            minijinja::Value::from_safe_string(format!("{}{}", base_path, articles_path)),
        );
        env.add_global("base_path", minijinja::Value::from_safe_string(base_path));
        env.add_global("admin_url", minijinja::Value::from_safe_string(admin_url));
        env.add_global("show_powered_by", show_powered_by);
        // テーマの文言（`locales/`）→ 組み込みの文言。値は HTML エスケープして差し込み、結果は安全な文字列として
        // 返す（文言はテンプレートと同じく信頼する。`<strong>` のようなマークアップを含むものがある）
        // `<html lang>` 用。接頭辞の言語があればそれ、無ければ文言の言語
        env.add_global(
            "locale",
            if url_locale.is_empty() {
                locale.clone()
            } else {
                url_locale
            },
        );
        env.add_function(
            "t",
            move |key: &str, kwargs: minijinja::value::Kwargs| -> minijinja::Value {
                let mut params = Vec::new();
                for name in kwargs.args() {
                    if let Ok(value) = kwargs.get::<minijinja::Value>(name) {
                        params.push((name.to_string(), value.to_string()));
                    }
                }
                minijinja::Value::from_safe_string(crate::messages::translate_with_theme(
                    &theme_messages,
                    &locale,
                    key,
                    &params,
                ))
            },
        );

        // インラインのスクリプトを出す（`{{ inline_script("コード") }}`）。Strict CSP（`[security].strict_csp`）では、
        // インラインのスクリプトは、ここで出して本文のハッシュを登録したものだけが動く。`consent` に同意の区分を
        // 入れると、同意のあとに実行する形で出す。コードは、`</script` と `<!--` を無害にして入れる
        env.add_function(
            "inline_script",
            |code: &str,
             kwargs: minijinja::value::Kwargs|
             -> std::result::Result<minijinja::Value, minijinja::Error> {
                let consent: Option<String> = kwargs.get("consent")?;
                kwargs.assert_all_used()?;
                if let Some(category) = &consent {
                    let valid = (1..=32).contains(&category.len())
                        && category.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
                        });
                    if !valid {
                        return Err(minijinja::Error::new(
                            minijinja::ErrorKind::InvalidOperation,
                            "inline_script: consent must be 1-32 characters of a-z, 0-9, - and _",
                        ));
                    }
                }
                Ok(minijinja::Value::from_safe_string(
                    aegis_core::csp::inline_script_tag(code, consent.as_deref()),
                ))
            },
        );

        // インラインのスタイルを出す（`{{ inline_style("CSS") }}`）。Strict CSP では、`<style>` は、ここで出して
        // 本文のハッシュを登録したものだけが効く（`style=""` 属性は別。docs/csp.md の 3.2）
        // `{% filter inline_style %}CSS{% endfilter %}` の形でも書ける（長い CSS はこちらが読みやすい）
        env.add_function("inline_style", |css: &str| {
            minijinja::Value::from_safe_string(aegis_core::csp::inline_style_tag(css))
        });
        env.add_filter("inline_style", |css: &str| {
            minijinja::Value::from_safe_string(aegis_core::csp::inline_style_tag(css))
        });

        env.set_loader(
            move |name: &str| -> std::result::Result<Option<String>, minijinja::Error> {
                // 1. 動的オーバーライド (プラグイン・インメモリ登録)
                if let Some(content) = dynamic_templates.get(name) {
                    return Ok(Some(content.clone()));
                }

                // 2. ファイルシステムからの読み込み
                if let Some(ref dir) = fs_dir {
                    let file_path = dir.join(name);
                    if file_path.exists() {
                        match std::fs::read_to_string(&file_path) {
                            Ok(content) => return Ok(Some(content)),
                            Err(e) => {
                                tracing::warn!(
                                    "Failed to read theme template {}: {}",
                                    file_path.display(),
                                    e
                                );
                            }
                        }
                    }
                }

                // 3. 組み込みデフォルトテンプレート
                match name {
                    "base.html" => Ok(Some(BASE_TEMPLATE.to_string())),
                    "index.html" => Ok(Some(INDEX_TEMPLATE.to_string())),
                    "front.html" => Ok(Some(FRONT_TEMPLATE.to_string())),
                    "category.html" => Ok(Some(CATEGORY_TEMPLATE.to_string())),
                    "tag.html" => Ok(Some(TAG_TEMPLATE.to_string())),
                    "tags.html" => Ok(Some(TAGS_TEMPLATE.to_string())),
                    "search.html" => Ok(Some(SEARCH_TEMPLATE.to_string())),
                    "contact.html" => Ok(Some(CONTACT_TEMPLATE.to_string())),
                    "consent.html" => Ok(Some(CONSENT_TEMPLATE.to_string())),
                    "notices.html" => Ok(Some(NOTICES_TEMPLATE.to_string())),
                    "article.html" => Ok(Some(ARTICLE_TEMPLATE.to_string())),
                    "page.html" => Ok(Some(PAGE_TEMPLATE.to_string())),
                    "blank.html" => Ok(Some(BLANK_TEMPLATE.to_string())),
                    "404.html" => Ok(Some(NOT_FOUND_TEMPLATE.to_string())),
                    "maintenance.html" => Ok(Some(MAINTENANCE_TEMPLATE.to_string())),
                    "shop_common.html" => Ok(Some(SHOP_COMMON_TEMPLATE.to_string())),
                    "products.html" => Ok(Some(PRODUCTS_TEMPLATE.to_string())),
                    "product.html" => Ok(Some(PRODUCT_TEMPLATE.to_string())),
                    "cart.html" => Ok(Some(CART_TEMPLATE.to_string())),
                    "order.html" => Ok(Some(ORDER_TEMPLATE.to_string())),
                    "account.html" => Ok(Some(ACCOUNT_TEMPLATE.to_string())),
                    "comments.html" => Ok(Some(COMMENTS_TEMPLATE.to_string())),
                    "reviews.html" => Ok(Some(REVIEWS_TEMPLATE.to_string())),
                    "forum_common.html" => Ok(Some(FORUM_COMMON_TEMPLATE.to_string())),
                    "forum_index.html" => Ok(Some(FORUM_INDEX_TEMPLATE.to_string())),
                    "forum_category.html" => Ok(Some(FORUM_CATEGORY_TEMPLATE.to_string())),
                    "forum_thread.html" => Ok(Some(FORUM_THREAD_TEMPLATE.to_string())),
                    _ => Ok(None),
                }
            },
        );

        env
    }
}

fn extract_extends_target(line: &str) -> Option<String> {
    let mut cursor = line;
    while let Some(start) = cursor.find("{%") {
        let after = &cursor[start + 2..];
        let Some(end) = after.find("%}") else { break };
        let tag = after[..end].trim();
        let tag = tag.strip_prefix('-').unwrap_or(tag).trim();
        let tag = tag.strip_suffix('-').unwrap_or(tag).trim();
        if let Some(rest) = tag.strip_prefix("extends") {
            let target = rest.trim();
            let quote = target.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &target[1..];
                if let Some(close) = inner.find(quote) {
                    return Some(inner[..close].to_string());
                }
            }
        }
        cursor = &after[end + 2..];
    }
    None
}

fn extract_block_names(line: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut cursor = line;
    while let Some(start) = cursor.find("{%") {
        let after = &cursor[start + 2..];
        let Some(end) = after.find("%}") else { break };
        let tag = after[..end].trim();
        let tag = tag.strip_prefix('-').unwrap_or(tag).trim();
        let tag = tag.strip_suffix('-').unwrap_or(tag).trim();
        if let Some(rest) = tag.strip_prefix("block") {
            let name = rest.split_whitespace().next().unwrap_or("").trim();
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                blocks.push(name.to_string());
            }
        }
        cursor = &after[end + 2..];
    }
    blocks
}

/// 組み込みの静的なスタイル（ブロックの見た目・`style` 属性の代わりのクラス）を `</head>` の前に足す。
/// `extra_head` に入れると、`on-render-page` のプラグインごとに渡して `<script>` の取り除きを掛けることになり、
/// 毎ページ何 KB も無駄に走査するので、プラグインが触れない描画の最後に足す。Strict CSP のためにハッシュも登録する
fn with_static_styles(mut html: String) -> String {
    let Some(at) = html.find("</head>") else {
        return html;
    };
    aegis_core::csp::record_styles_in(crate::builtins::BLOCK_STYLES);
    aegis_core::csp::record_styles_in(crate::builtins::UTILITY_STYLES);
    let mut block = String::with_capacity(
        crate::builtins::BLOCK_STYLES.len() + crate::builtins::UTILITY_STYLES.len() + 4,
    );
    block.push_str(crate::builtins::BLOCK_STYLES);
    block.push('\n');
    block.push_str(crate::builtins::UTILITY_STYLES);
    block.push('\n');
    html.insert_str(at, &block);
    html
}

/// テーマの `theme.json` の `csp`（無い・誤りなら空。誤りは警告を出す）
fn load_theme_csp(theme_dir: &Path) -> crate::manifest::ThemeCsp {
    let Some(csp) = ThemeManifest::load_from_dir(theme_dir).and_then(|m| m.csp) else {
        return crate::manifest::ThemeCsp::default();
    };
    match csp.validate() {
        Ok(()) => csp,
        Err(e) => {
            tracing::warn!(
                "Theme {}: theme.json is ignored for the CSP: {}",
                theme_dir.display(),
                e
            );
            crate::manifest::ThemeCsp::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_core::ContentSummary;

    #[test]
    fn test_render_builtin_base_and_index() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        assert_eq!(engine.active_theme(), "default");

        let ctx = PageRenderContext {
            site_title: "Test Aegis Site".to_string(),
            site_description: "A fast secure blog".to_string(),
            template: "index.html".to_string(),
            content_type: "index".to_string(),
            title: "".to_string(),
            slug: "".to_string(),
            content_html: "".to_string(),
            author: None,
            published_at: None,
            updated_at: None,
            fields: HashMap::new(),
            relations: HashMap::new(),
            items: vec![ContentSummary {
                id: "1".to_string(),
                content_type: "article".to_string(),
                title: "First Post".to_string(),
                slug: "first-post".to_string(),
                excerpt: "This is a summary".to_string(),
                author_id: Some("takumi".to_string()),
                published_at: Some("2026-10-22".to_string()),
                created_at: "2026-10-22".to_string(),
                fields: HashMap::from([(
                    "url".to_string(),
                    serde_json::json!("/articles/first-post"),
                )]),
                relations: HashMap::new(),
            }],
            extra_css: "".to_string(),
            extra_head: "".to_string(),
            theme_vars: HashMap::new(),
            pagination: None,
            comments: None,
            related_articles: Vec::new(),
            ..Default::default()
        };

        // `fields.url` は自動エスケープされる（`/` → `&#x2f;`。ブラウザは同じ URL として読む）
        let html = engine
            .render("index.html", &ctx)
            .expect("Render failed")
            .replace("&#x2f;", "/");
        assert!(html.contains("Test Aegis Site"));
        assert!(html.contains("First Post"));
        assert!(html.contains("/articles/first-post"));
        assert!(html.contains("Powered by <strong>AegisCMS</strong>"));
    }

    #[test]
    fn test_powered_by_can_be_hidden_in_every_bundled_theme() {
        let ctx = PageRenderContext {
            site_title: "Quiet Site".to_string(),
            template: "index.html".to_string(),
            ..Default::default()
        };
        let themes_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let mut themes: Vec<String> = std::fs::read_dir(&themes_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        // 組み込みのテンプレート（テーマのディレクトリが無い場合）
        themes.push("non-existent-theme".to_string());
        for theme in themes {
            let shown = ThemeEngine::new(&themes_dir, &theme)
                .render("index.html", &ctx)
                .unwrap();
            let hidden = ThemeEngine::new(&themes_dir, &theme)
                .with_powered_by(false)
                .render("index.html", &ctx)
                .unwrap();
            assert!(hidden.contains("Quiet Site"), "{}", theme);
            for mark in ["AegisCMS", "AEGIS-WASM"] {
                assert!(!hidden.contains(mark), "{}: {}", theme, mark);
            }
            assert_ne!(shown, hidden, "{} has no powered-by mark to hide", theme);
        }
    }

    #[test]
    fn test_admin_link_follows_admin_url_in_every_bundled_theme() {
        let ctx = PageRenderContext {
            site_title: "Quiet Site".to_string(),
            template: "index.html".to_string(),
            ..Default::default()
        };
        let themes_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let mut themes: Vec<String> = std::fs::read_dir(&themes_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        themes.push("non-existent-theme".to_string());
        for theme in themes {
            let render = |engine: ThemeEngine| engine.render("index.html", &ctx).unwrap();
            // 既定は {base_path}/admin/
            let default = render(ThemeEngine::new(&themes_dir, &theme));
            assert!(default.contains(r#"href="/admin/""#), "{}", theme);
            // パスを変えたら、そのパスへ
            let custom = render(ThemeEngine::new(&themes_dir, &theme).with_admin_url("/cms/back/"));
            assert!(custom.contains(r#"href="/cms/back/""#), "{}", theme);
            assert!(!custom.contains(r#"href="/admin/""#), "{}", theme);
            // 空ならリンクごと出さない（パスも漏れない）
            let hidden = render(ThemeEngine::new(&themes_dir, &theme).with_admin_url(""));
            assert!(!hidden.contains("/admin"), "{}", theme);
            assert!(!hidden.contains("Admin Studio"), "{}", theme);
        }
    }

    #[test]
    fn test_render_links_under_base_path() {
        let engine =
            ThemeEngine::new(Path::new("non_existent_dir"), "default").with_base_path("/cms");
        let ctx = PageRenderContext {
            site_title: "Sub-path Site".to_string(),
            template: "index.html".to_string(),
            items: vec![ContentSummary {
                title: "First Post".to_string(),
                slug: "first-post".to_string(),
                // 記事のリンクはホストが `fields.url`（`base_path` と `public_path` 込み）で渡す
                fields: HashMap::from([(
                    "url".to_string(),
                    serde_json::json!("/cms/articles/first-post"),
                )]),
                ..Default::default()
            }],
            ..Default::default()
        };

        let html = engine
            .render("index.html", &ctx)
            .expect("Render failed")
            .replace("&#x2f;", "/");
        assert!(html.contains(r#"href="/cms/articles/first-post""#));
        assert!(html.contains(r#"href="/cms/admin/""#));
        assert!(html.contains(r#"href="/cms/""#));
        assert!(!html.contains(r#"href="/articles/"#));
    }

    #[test]
    fn test_render_builtin_article_with_none_author() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        let ctx = PageRenderContext {
            site_title: "Test Aegis Site".to_string(),
            site_description: "A fast secure blog".to_string(),
            template: "article.html".to_string(),
            content_type: "article".to_string(),
            title: "Test Story Without Author".to_string(),
            slug: "test-story".to_string(),
            content_html: "<p>Hello world body</p>".to_string(),
            author: None,
            published_at: None,
            updated_at: None,
            fields: HashMap::new(),
            relations: HashMap::new(),
            items: Vec::new(),
            extra_css: "".to_string(),
            extra_head: "".to_string(),
            theme_vars: HashMap::new(),
            pagination: None,
            comments: None,
            related_articles: Vec::new(),
            ..Default::default()
        };

        let html = engine
            .render("article.html", &ctx)
            .expect("Article render must succeed even if author and published_at are None");
        assert!(html.contains("Test Story Without Author"));
        assert!(html.contains("Hello world body"));
        assert!(html.contains("Aegis Author"));
    }

    #[test]
    fn test_render_builtin_blank_template() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        let ctx = PageRenderContext {
            site_title: "Landing Site".to_string(),
            site_description: "LP Description".to_string(),
            template: "blank.html".to_string(),
            content_type: "page".to_string(),
            title: "Special Campaign".to_string(),
            slug: "campaign".to_string(),
            content_html: "<section class=\"full-hero\"><h1>Hero Content</h1></section>"
                .to_string(),
            author: None,
            published_at: None,
            updated_at: None,
            fields: HashMap::new(),
            relations: HashMap::new(),
            items: Vec::new(),
            extra_css: ".full-hero { width: 100%; }".to_string(),
            extra_head: "<meta name=\"custom\" content=\"val\">".to_string(),
            theme_vars: HashMap::new(),
            pagination: None,
            comments: None,
            related_articles: Vec::new(),
            ..Default::default()
        };

        let html = engine
            .render("blank.html", &ctx)
            .expect("Blank template render failed");
        assert!(html.contains("<title>Special Campaign | Landing Site</title>"));
        assert!(html.contains("<meta name=\"custom\" content=\"val\">"));
        assert!(html.contains(".full-hero { width: 100%; }"));
        assert!(html.contains("<section class=\"full-hero\"><h1>Hero Content</h1></section>"));
        // base.html 由来のヘッダー・フッター（例: "Admin Studio", "Powered by"）が含まれないことを検証
        assert!(!html.contains("site-header"));
        assert!(!html.contains("site-footer"));
    }

    #[test]
    fn test_dynamic_theme_switching() {
        let temp_base = std::env::temp_dir().join(format!(
            "aegis_theme_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let themes_dir = temp_base.as_path();
        let _ = std::fs::create_dir_all(themes_dir);

        // テスト用のカスタムテーマディレクトリを作成
        let custom_theme_dir = themes_dir.join("cyber-punk");
        let tpl_dir = custom_theme_dir.join("templates");
        std::fs::create_dir_all(&tpl_dir).unwrap();

        // theme.json を配置
        let manifest = r#"{
            "id": "cyber-punk",
            "name": "Cyberpunk Neon",
            "version": "1.0.0",
            "description": "Neon vibes",
            "tags": ["neon", "cyber"]
        }"#;
        std::fs::write(custom_theme_dir.join("theme.json"), manifest).unwrap();

        // カスタム index.html を配置
        let custom_index =
            r#"<!DOCTYPE html><html><body><h1>NEON: {{ site_title }}</h1></body></html>"#;
        std::fs::write(tpl_dir.join("index.html"), custom_index).unwrap();

        let engine = ThemeEngine::new(themes_dir, "default");
        assert_eq!(engine.active_theme(), "default");

        // 一覧取得
        let list = engine.list_installed_themes();
        assert!(list.iter().any(|t| t.manifest.id == "cyber-punk"));
        assert!(list.iter().any(|t| t.manifest.id == "default"));

        // 切り替え実行
        engine
            .set_active_theme("cyber-punk")
            .expect("Should switch to cyber-punk");
        assert_eq!(engine.active_theme(), "cyber-punk");

        let ctx = PageRenderContext {
            site_title: "Matrix Online".to_string(),
            site_description: "".to_string(),
            template: "index.html".to_string(),
            content_type: "index".to_string(),
            title: "".to_string(),
            slug: "".to_string(),
            content_html: "".to_string(),
            author: None,
            published_at: None,
            updated_at: None,
            fields: HashMap::new(),
            relations: HashMap::new(),
            items: vec![],
            extra_css: "".to_string(),
            extra_head: "".to_string(),
            theme_vars: HashMap::new(),
            pagination: None,
            comments: None,
            related_articles: Vec::new(),
            ..Default::default()
        };

        let html = engine.render("index.html", &ctx).unwrap();
        assert!(html.contains("<h1>NEON: Matrix Online</h1>"));

        // 存在しないテーマへの切り替えはエラー
        assert!(engine.set_active_theme("non-existent-theme").is_err());
    }

    #[test]
    fn test_installed_themes_take_precedence_over_bundled_ones() {
        let root = std::env::temp_dir().join(format!(
            "aegis_theme_dirs_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let installed = root.join("installed");
        let bundled = root.join("bundled");
        let theme = |dir: &Path, id: &str, name: &str| {
            let d = dir.join(id);
            std::fs::create_dir_all(d.join("assets")).unwrap();
            std::fs::write(
                d.join("theme.json"),
                format!(r#"{{"id": "{id}", "name": "{name}", "version": "1.0.0"}}"#),
            )
            .unwrap();
        };
        theme(&bundled, "paper", "Paper (bundled)");
        theme(&bundled, "ink", "Ink (bundled)");
        theme(&installed, "ink", "Ink (installed)");
        theme(&installed, "mine", "Mine");

        let engine = ThemeEngine::with_dirs(&installed, Some(&bundled), "paper");
        assert_eq!(engine.theme_dir("paper"), bundled.join("paper"));
        assert_eq!(engine.theme_dir("ink"), installed.join("ink"));
        assert_eq!(engine.theme_dir("none"), installed.join("none"));
        assert_eq!(
            engine.theme_assets_dir("paper"),
            Some(bundled.join("paper").join("assets"))
        );

        let mut names: Vec<_> = engine
            .list_installed_themes()
            .into_iter()
            .map(|t| t.manifest.name)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Aegis Dark Core (Built-in)",
                "Ink (installed)",
                "Mine",
                "Paper (bundled)"
            ]
        );

        // 同梱のテーマにも、インストールしたテーマにも切り替えられる
        engine.set_active_theme("ink").unwrap();
        engine.set_active_theme("paper").unwrap();
        assert!(engine.set_active_theme("none").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_theme_strings_come_before_the_built_in_ones() {
        let root = std::env::temp_dir().join(format!(
            "aegis_theme_locales_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("speaks");
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::create_dir_all(dir.join("locales")).unwrap();
        std::fs::write(
            dir.join("theme.json"),
            r#"{"id": "speaks", "name": "Speaks", "version": "1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("templates").join("index.html"),
            r#"{{ t("theme.speaks.hello", name="<b>") }}|{{ t("theme.speaks.only_en") }}|{{ t("pagination.previous") }}|{{ t("nav.home") }}|{{ t("theme.speaks.items", n=2) }}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("locales").join("en.json"),
            r#"{"theme.speaks.hello": "Hello {name}", "theme.speaks.only_en": "English only",
                "pagination.previous": "Back", "theme.speaks.items.one": "{n} item",
                "theme.speaks.items.other": "{n} items"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("locales").join("ja.json"),
            r#"{"theme.speaks.hello": "こんにちは {name}", "nav.home": "トップ",
                "theme.speaks.items.other": "{n} 件"}"#,
        )
        .unwrap();
        let ctx = PageRenderContext::default();

        // en: the theme's English strings, also replacing a built-in one; built-in keys otherwise
        let en = ThemeEngine::new(&root, "speaks").with_locale("en");
        assert_eq!(
            en.render("index.html", &ctx).unwrap(),
            "Hello &lt;b&gt;|English only|Back|Home|2 items"
        );

        // ja: the theme's Japanese → the built-in Japanese → the theme's English
        let ja = ThemeEngine::new(&root, "speaks").with_locale("ja");
        assert_eq!(
            ja.render("index.html", &ctx).unwrap(),
            "こんにちは &lt;b&gt;|English only|前へ|トップ|2 件"
        );

        // The package check accepts these files, and refuses other files and shapes
        assert!(en.validate_theme_package(&dir).is_err(), "no base.html yet");
        std::fs::write(dir.join("templates").join("base.html"), "x").unwrap();
        assert!(en.validate_theme_package(&dir).is_ok());
        std::fs::write(dir.join("locales").join("notes.txt"), "x").unwrap();
        assert!(en.validate_theme_package(&dir).is_err());
        std::fs::remove_file(dir.join("locales").join("notes.txt")).unwrap();
        std::fs::write(dir.join("locales").join("fr.json"), r#"{"a": 1}"#).unwrap();
        let err = en.validate_theme_package(&dir).unwrap_err().to_string();
        assert!(err.contains("locales/fr.json"), "{err}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_validate_theme_package() {
        let temp_base = std::env::temp_dir().join(format!(
            "aegis_theme_pkg_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let theme_path = temp_base.join("my-cool-theme");
        std::fs::create_dir_all(&theme_path).unwrap();

        let engine = ThemeEngine::new(&temp_base, "default");

        // 1. theme.json がない場合はエラー
        assert!(engine.validate_theme_package(&theme_path).is_err());

        // 2. theme.json を作成
        std::fs::write(
            theme_path.join("theme.json"),
            r#"{"id":"my-cool-theme","name":"Cool Theme"}"#,
        )
        .unwrap();
        // templates がないのでエラー
        assert!(engine.validate_theme_package(&theme_path).is_err());

        // 3. templates/base.html を作成
        let tpl_dir = theme_path.join("templates");
        std::fs::create_dir_all(&tpl_dir).unwrap();
        std::fs::write(
            tpl_dir.join("base.html"),
            "<html><body>{% block content %}{% endblock %}</body></html>",
        )
        .unwrap();

        // 成功
        let manifest = engine.validate_theme_package(&theme_path).unwrap();
        assert_eq!(manifest.id, "my-cool-theme");

        // 4. min_aegis_version の検証
        std::fs::write(
            theme_path.join("theme.json"),
            r#"{"id":"my-cool-theme","name":"Cool Theme","min_aegis_version":"99.0.0"}"#,
        )
        .unwrap();
        let err = engine.validate_theme_package(&theme_path);
        assert!(err.is_err());
        assert!(err
            .unwrap_err()
            .to_string()
            .contains("Package requires Aegis version >="));

        // 5. 署名必須ポリシーの検証（trusted_keys 未設定、および signature.json 不在）
        std::fs::write(
            theme_path.join("theme.json"),
            r#"{"id":"my-cool-theme","name":"Cool Theme"}"#,
        )
        .unwrap();
        let err = engine.validate_theme_package_with_policy(&theme_path, None, true);
        assert!(err.is_err());
        assert!(err
            .unwrap_err()
            .to_string()
            .contains("no trusted public keys are configured"));

        let trusted =
            vec!["0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()];
        let err = engine.validate_theme_package_with_policy(&theme_path, Some(&trusted), true);
        assert!(err.is_err());
        assert!(err
            .unwrap_err()
            .to_string()
            .contains("Package signature required by policy, but 'signature.json' was not found"));

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[test]
    fn test_forum_thread_template_shows_short_dates_and_reply_anchor() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        let mut fields = HashMap::new();
        fields.insert(
            "category".to_string(),
            serde_json::json!({ "slug": "general", "name": "General" }),
        );
        fields.insert(
            "thread".to_string(),
            serde_json::json!({
                "id": "t1", "title": "Hello", "author_name": "Ann", "post_count": 2,
                "is_pinned": false, "is_locked": false,
                "created_at": "2026-10-25T09:05:07.123456Z",
            }),
        );
        fields.insert(
            "posts".to_string(),
            serde_json::json!([
                {
                    "id": "p1", "post_number": 1, "author_name": "Ann", "author_initial": "A",
                    "is_author_staff": false, "body_html": "<p>Hi</p>",
                    "created_at": "2026-10-25T09:05:07.123456Z", "reply_to_number": null,
                },
                {
                    "id": "p2", "post_number": 2, "author_name": "Bob", "author_initial": "B",
                    "is_author_staff": false, "body_html": "<p>Re</p>",
                    "created_at": "2026-10-26T10:30:00.000000Z", "reply_to_number": 1,
                },
            ]),
        );
        let ctx = PageRenderContext {
            site_title: "Forum".to_string(),
            site_description: String::new(),
            template: "forum_thread.html".to_string(),
            content_type: "forum".to_string(),
            title: "Hello".to_string(),
            slug: String::new(),
            content_html: String::new(),
            author: None,
            published_at: None,
            updated_at: None,
            fields,
            relations: HashMap::new(),
            items: Vec::new(),
            extra_css: String::new(),
            extra_head: String::new(),
            theme_vars: HashMap::new(),
            pagination: None,
            comments: None,
            related_articles: Vec::new(),
            ..Default::default()
        };
        let html = engine.render("forum_thread.html", &ctx).unwrap();
        assert!(html.contains(">2026-10-25 09:05</time>"), "{html}");
        assert!(html.contains(">2026-10-26 10:30</time>"), "{html}");
        assert!(html.contains(">2026-10-25</time>"), "{html}");
        assert!(!html.contains(">2026-10-25T09:05:07"), "{html}");
        // only the reply shows `>>1`, linking to the post it answers
        assert_eq!(html.matches("&gt;&gt;1</a>").count(), 1, "{html}");
        assert!(html.contains("href=\"#post-1\">&gt;&gt;1</a>"), "{html}");
        // link buttons keep their own text colour
        assert!(html.contains(".aegis-forum a:not(.aegis-forum-btn) { color: inherit;"));
        assert!(!html.contains(".aegis-forum a { color: inherit"));
    }

    #[test]
    fn test_date_filters_are_char_boundary_safe() {
        let env = ThemeEngine::build_environment(
            HashMap::new(),
            None,
            Globals {
                queries: new_queries_handle(),
                base_path: String::new(),
                articles_path: "/articles".to_string(),
                admin_url: None,
                show_powered_by: true,
                locale: "en".to_string(),
                url_locale: String::new(),
                theme_messages: Default::default(),
            },
        );
        let out = env
            .render_str(
                "{{ a | date_short }}|{{ a | datetime_short }}|{{ b | date_short }}|{{ b | datetime_short }}|{{ missing | date_short }}|{{ missing | datetime_short }}",
                minijinja::context! { a => "2026-10-25T09:05:07Z", b => "あいうえおかきくけこ" },
            )
            .unwrap();
        assert_eq!(
            out,
            "2026-10-25|2026-10-25 09:05|あいうえおかきくけこ|あいうえおかきくけこ||"
        );
    }

    #[test]
    fn test_render_diagnosed_reports_the_template_and_line() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        let ctx = PageRenderContext::default();

        engine.register_template(
            "syntax.html",
            "<p>ok</p>
<p>{% if %}</p>
",
        );
        let err = engine.render_diagnosed("syntax.html", &ctx).unwrap_err();
        assert_eq!(err.template.as_deref(), Some("syntax.html"));
        assert_eq!(err.line, Some(2));

        // 描画時のエラーは、`include` の先のテンプレートと行を指す
        engine.register_template(
            "part.html",
            "a
b
{{ 1 / 0 }}
",
        );
        engine.register_template("page.html", "{% include 'part.html' %}");
        let err = engine.render_diagnosed("page.html", &ctx).unwrap_err();
        assert_eq!(err.template.as_deref(), Some("part.html"));
        assert_eq!(err.line, Some(3));

        let err = engine.render_diagnosed("missing.html", &ctx).unwrap_err();
        assert!(err.message.contains("missing.html"), "{}", err.message);

        engine.register_template("ok.html", "fine");
        assert_eq!(engine.render_diagnosed("ok.html", &ctx).unwrap(), "fine");
    }

    #[test]
    fn test_template_blocks_and_render_block_diagnosed() {
        let tmp = std::env::temp_dir();
        let engine = ThemeEngine::new(tmp.as_path(), "mytheme").with_template_reload(true);
        engine.register_template(
            "base.html",
            "<!DOCTYPE html><html><body><header>{% block header %}Default Header{% endblock %}</header><main>{% block content %}{% endblock %}</main></body></html>",
        );
        engine.register_template(
            "child.html",
            "{% extends 'base.html' %}{% block content %}<h1>Child Content: {{ title }}</h1>{% endblock %}",
        );

        let blocks = engine.template_blocks("child.html");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].name, "content");
        assert_eq!(blocks[0].template, "child.html");
        assert_eq!(blocks[0].line, 1);
        assert_eq!(blocks[1].name, "header");
        assert_eq!(blocks[1].template, "base.html");
        assert_eq!(blocks[1].line, 1);

        let ctx = PageRenderContext {
            title: "Hello World".to_string(),
            ..Default::default()
        };

        let rendered_header = engine
            .render_block_diagnosed("child.html", "header", &ctx)
            .unwrap();
        assert_eq!(rendered_header, "Default Header");

        let rendered_content = engine
            .render_block_diagnosed("child.html", "content", &ctx)
            .unwrap();
        assert_eq!(rendered_content, "<h1>Child Content: Hello World</h1>");
    }

    /// `{{ inline_script("コード") }}`: インラインのスクリプトのタグを出し、本文のハッシュを登録する
    /// （Strict CSP の `script-src` に入る。`[security].strict_csp`）
    #[tokio::test]
    async fn test_inline_script_emits_the_tag_and_registers_its_hash() {
        let engine = ThemeEngine::new(Path::new("non_existent_dir"), "default");
        engine.register_template(
            "scripts.html",
            "{{ inline_script(\"var a = 1;\") }}|{{ inline_script(\"track();\", consent=\"analytics\") }}|{{ inline_script(\"x='</script><script>evil()'\") }}",
        );
        let ctx = PageRenderContext::default();
        let (html, hashes) =
            aegis_core::csp::collect_script_hashes(|body| body.to_string(), async {
                engine.render("scripts.html", &ctx).unwrap()
            })
            .await;
        let parts: Vec<&str> = html.split('|').collect();
        assert_eq!(parts[0], "<script>var a = 1;</script>");
        assert_eq!(
            parts[1],
            r#"<script type="text/plain" data-aegis-consent="analytics">track();</script>"#
        );
        // `</script` は無害にする（タグを閉じて、別のスクリプトを始められない）
        assert_eq!(parts[2].matches("</script>").count(), 1, "{}", parts[2]);
        // 出したとおりの本文のハッシュが、3 つとも登録される
        assert_eq!(hashes.len(), 3, "{hashes:?}");
        assert!(hashes.contains(&aegis_core::csp::script_hash("var a = 1;")));
        assert!(hashes.contains(&aegis_core::csp::script_hash("track();")));

        // 不正な同意の区分は、描画のエラー（属性を壊せない）
        engine.register_template(
            "bad.html",
            "{{ inline_script(\"a()\", consent=\"x\\\" onload=\\\"y\") }}",
        );
        assert!(engine.render("bad.html", &ctx).is_err());
    }

    /// `theme.json` の `csp`（スタイル・フォント・画像のホスト）: アクティブなテーマのものが返り、切り替えで変わる
    #[test]
    fn test_the_active_theme_declares_its_csp_hosts() {
        let themes = std::env::temp_dir().join(format!(
            "aegis_theme_csp_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (id, csp) in [
            (
                "fonts",
                r#", "csp": {"style_domains": ["fonts.googleapis.com"], "font_domains": ["fonts.gstatic.com"]}"#,
            ),
            ("plain", ""),
        ] {
            std::fs::create_dir_all(themes.join(id).join("templates")).unwrap();
            std::fs::write(
                themes.join(id).join("theme.json"),
                format!(r#"{{"id": "{id}", "name": "{id}", "version": "1.0.0"{csp}}}"#),
            )
            .unwrap();
        }
        let engine = ThemeEngine::new(&themes, "fonts");
        let csp = engine.active_csp();
        assert_eq!(csp.style_domains, ["fonts.googleapis.com"]);
        assert_eq!(csp.font_domains, ["fonts.gstatic.com"]);
        assert!(csp.img_domains.is_empty());
        // 宣言の無いテーマは空
        engine.set_active_theme("plain").unwrap();
        assert!(engine.active_csp().is_empty());
        engine.set_active_theme("default").unwrap();
        assert!(engine.active_csp().is_empty());
        engine.set_active_theme("fonts").unwrap();
        assert!(!engine.active_csp().is_empty());
        let _ = std::fs::remove_dir_all(&themes);
    }

    /// 宣言できるのはホスト名だけ（ワイルドカード・スキーム・パス・ポートは不可）。誤りのあるテーマは導入できず、
    /// 動いているテーマの宣言が誤っているときは、無視する（CSP に何も足さない）
    #[test]
    fn test_theme_csp_hosts_are_validated() {
        use crate::manifest::ThemeCsp;
        let ok = ThemeCsp {
            style_domains: vec!["fonts.googleapis.com".into()],
            font_domains: vec!["fonts.gstatic.com".into()],
            img_domains: vec![],
        };
        ok.validate().unwrap();
        for bad in [
            "*.googleapis.com",
            "https://fonts.googleapis.com",
            "fonts.googleapis.com/css",
            "fonts.googleapis.com:443",
            "localhost",
            "a b.com",
        ] {
            let csp = ThemeCsp {
                style_domains: vec![bad.into()],
                ..Default::default()
            };
            assert!(csp.validate().is_err(), "{bad}");
        }
        let many = ThemeCsp {
            img_domains: (0..11).map(|i| format!("h{i}.example.com")).collect(),
            ..Default::default()
        };
        assert!(many.validate().is_err());

        let temp = std::env::temp_dir().join(format!(
            "aegis_theme_csp_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let theme = temp.join("bad-theme");
        std::fs::create_dir_all(theme.join("templates")).unwrap();
        std::fs::write(
            theme.join("templates").join("base.html"),
            "<html>{% block content %}{% endblock %}</html>",
        )
        .unwrap();
        std::fs::write(
            theme.join("theme.json"),
            r#"{"id":"bad-theme","name":"Bad","csp":{"style_domains":["*.evil.com"]}}"#,
        )
        .unwrap();
        let engine = ThemeEngine::new(&temp, "bad-theme");
        assert!(engine.validate_theme_package(&theme).is_err());
        assert!(engine.active_csp().is_empty());
        std::fs::remove_dir_all(&temp).ok();
    }
    #[test]
    fn test_queries_global_reads_the_result_of_the_page_language() {
        let handle = new_queries_handle();
        let engine =
            ThemeEngine::new(Path::new("themes-none"), "none").with_queries(handle.clone());
        engine.register_template("q.html", "{{ queries.names[0] }}|{{ queries.only_ja[0] }}");
        let mut map = serde_json::Map::new();
        map.insert("names".into(), serde_json::json!(["ja"]));
        map.insert("names@en".into(), serde_json::json!(["en"]));
        map.insert("only_ja".into(), serde_json::json!(["x"]));
        *handle.write().unwrap() = Arc::new(map);
        let ctx = PageRenderContext::default();
        assert_eq!(engine.render("q.html", &ctx).unwrap().trim(), "ja|x");
        // 言語の接頭辞の下では、その言語の結果。無い名前は原文の言語の結果
        assert_eq!(
            engine.render_in("en", "q.html", &ctx).unwrap().trim(),
            "en|x"
        );
    }

    #[test]
    fn test_queries_global_reads_the_latest_results_without_rebuilding() {
        let handle = new_queries_handle();
        let engine =
            ThemeEngine::new(Path::new("themes-none"), "none").with_queries(handle.clone());
        engine.register_template(
            "q.html",
            "{% for r in queries.by_brand %}{{ r.brand }}={{ r.n }};{% endfor %}|{{ queries.missing is undefined }}|{{ queries.case_count[0].n if queries.case_count else '' }}",
        );
        let ctx = PageRenderContext::default();
        // 結果が無い間は、どの名前も未定義（描画は失敗しない）
        assert_eq!(engine.render("q.html", &ctx).unwrap().trim(), "|True|");
        // 入れ物を差し替えると、環境を作り直さなくても次の描画に見える
        let mut map = serde_json::Map::new();
        map.insert(
            "by_brand".into(),
            serde_json::json!([{"brand": "A", "n": 2}, {"brand": "B", "n": 1}]),
        );
        map.insert("case_count".into(), serde_json::json!([{"n": 87}]));
        *handle.write().unwrap() = Arc::new(map);
        assert_eq!(
            engine.render("q.html", &ctx).unwrap().trim(),
            "A=2;B=1;|True|87"
        );
    }
}
