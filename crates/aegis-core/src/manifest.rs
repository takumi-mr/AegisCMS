use serde::{Deserialize, Serialize};

/// プラグインのマニフェスト (`plugin.manifest.json`)。
/// テーマ (`theme.json`) と同じく、将来のストアからの配布・インストールを見据えたメタデータを持つ
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginManifest {
    /// プラグインの一意識別子（`is_valid_plugin_name`、例: "slack-notifier"）。
    /// インストール先のディレクトリ名 (`plugins/<name>/`) と `[plugins].enabled` に使う
    pub name: String,
    pub version: String,
    pub entrypoint: String,
    /// 表示名（例: "Slack Notifier"）。省略時は `name`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 概要・説明文
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<PackageAuthor>,
    /// ライセンス（例: "MIT", "Apache-2.0"）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// 対応する最小 AegisCMS バージョン
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_aegis_version: Option<String>,
    /// 対応するプラグイン ABI のバージョン（`PLUGIN_ABI_VERSION`）。
    /// 省略時は検査しない。ホストより新しい ABI を要求するプラグインは読み込まない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abi_version: Option<u32>,
    #[serde(default)]
    pub capabilities: PluginCapabilities,
    #[serde(default)]
    pub resource_limits: PluginResourceLimits,
    /// 本文に置けるカスタムブロック（`render-blocks` フックで HTML にする）。
    /// 保存するブロックの名前は `<プラグイン名>/<ブロック名>`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockDefinition>,
    /// 設定項目の宣言。Admin Studio のプラグイン設定に入力欄として出て、保存時に値を検査する。
    /// 値は `[plugins.settings.<名前>]` と同じ場所に文字列で保存され、プラグインは `config::get` で読む
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingDefinition>,
}

/// 文字列、または言語ごとの文字列（`{"en": "Link card", "ja": "リンクカード"}`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum LocalizedText {
    Plain(String),
    Localized(std::collections::BTreeMap<String, String>),
}

impl LocalizedText {
    /// 空でない文字列があるか
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Plain(s) => s.trim().is_empty(),
            Self::Localized(map) => map.values().all(|s| s.trim().is_empty()),
        }
    }
}

/// プラグインが提供するカスタムブロックの宣言（`plugin.manifest.json` の `blocks`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockDefinition {
    /// ブロック名（プラグイン名と同じ形式。保存する名前は `<プラグイン名>/<name>`）
    pub name: String,
    /// Admin Studio に出す名前
    pub label: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    /// 編集画面の入力欄。値はブロックの `attributes` に `name` をキーにして入る
    #[serde(default)]
    pub fields: Vec<BlockField>,
    /// `true` なら、Admin Studio の属性のフォームに「再取得」ボタンを出す。押すと、ブロックに
    /// `refresh: true` の属性を付けて `transform-content-ast` を通し、プラグインが属性を作り直す
    /// （プラグインは作り直したら `refresh` を外す）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refreshable: bool,
}

/// カスタムブロックの入力欄
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockField {
    /// 属性名（英字で始まり、英数字と `_` のみ）
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: BlockFieldType,
    pub label: LocalizedText,
    #[serde(default)]
    pub required: bool,
    /// 新しく置いたブロックの初期値
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    /// `select` の選択肢
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<BlockFieldOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<LocalizedText>,
    /// 入力欄の下に出す説明
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<LocalizedText>,
    /// `list` の 1 項目の入力欄（`list` のときだけ。`list` の中に `list` は置けない）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<BlockField>,
    /// `list` の項目数の上限（1〜100。省略すると 100）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<usize>,
    /// `true` なら、自動翻訳（`translate` フック）がこの入力の値を訳す（`string` / `text` だけ。
    /// 宣言しない入力は、翻訳版にも原文の値のまま入る。docs/i18n.md の 6.2）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub translatable: bool,
}

/// `list` の項目数の上限（宣言できる `max_items` の最大でもある）
pub const MAX_LIST_ITEMS: usize = 100;

/// 入力欄の種類
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BlockFieldType {
    /// 1 行の文字列
    String,
    /// 複数行の文字列
    Text,
    Url,
    Number,
    Boolean,
    Select,
    /// 画像の URL（アップロード・メディアライブラリから選べる）
    Image,
    /// 項目を増やせる繰り返し。`fields` の入力欄を 1 項目として、値は項目（オブジェクト）の配列
    List,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockFieldOption {
    pub value: String,
    pub label: LocalizedText,
}

/// プラグインの設定項目の宣言（`plugin.manifest.json` の `settings`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SettingDefinition {
    /// 設定のキー（英字で始まり、英数字と `_` のみ）。プラグインが `config::get(key)` で読む
    pub key: String,
    #[serde(rename = "type")]
    pub setting_type: SettingType,
    pub label: LocalizedText,
    /// 入力欄の下に出す説明
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    /// 未設定のときにプラグインが使う値。入力欄の薄い文字（プレースホルダー）に出す。
    /// 保存はされない（空欄は「未設定」で、プラグインが既定値を使う）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    /// `select` の選択肢
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<BlockFieldOption>,
    /// `number` の下限・上限
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// 入力する文字数の上限（`string` 既定 500、`text` 既定 20000、`url` 既定 2000）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<LocalizedText>,
}

/// 設定項目の種類。値は常に文字列で保存する（`boolean` は `true` / `false`、`number` は 10 進数）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SettingType {
    /// 1 行の文字列
    String,
    /// 複数行の文字列
    Text,
    /// `http://`・`https://` か、`/` で始まる相対 URL
    Url,
    Number,
    Boolean,
    Select,
    /// CSS の色（`#hex`・`rgb()`・`hsl()`・`var(--名前)`・色名）
    Color,
}

impl SettingDefinition {
    /// `default` を保存と同じ文字列にしたもの
    pub fn default_text(&self) -> Option<String> {
        match self.default.as_ref()? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    /// 保存しようとしている値を検査する。空文字は「未設定」なので常に通る
    pub fn validate_value(&self, value: &str) -> std::result::Result<(), String> {
        if value.is_empty() {
            return Ok(());
        }
        let too_long = |max: usize| {
            (value.chars().count() > max).then(|| format!("must be {} characters or fewer", max))
        };
        let has_control = |allow_newlines: bool| {
            value
                .chars()
                .any(|c| c.is_control() && !(allow_newlines && matches!(c, '\n' | '\r' | '\t')))
        };
        match self.setting_type {
            SettingType::String => {
                if let Some(m) = too_long(self.max_length.unwrap_or(500)) {
                    return Err(m);
                }
                if has_control(false) {
                    return Err("must not contain control characters".to_string());
                }
            }
            SettingType::Text => {
                if let Some(m) = too_long(self.max_length.unwrap_or(20_000)) {
                    return Err(m);
                }
                if has_control(true) {
                    return Err("must not contain control characters".to_string());
                }
            }
            SettingType::Url => {
                if let Some(m) = too_long(self.max_length.unwrap_or(2000)) {
                    return Err(m);
                }
                let allowed_start = value.starts_with("http://")
                    || value.starts_with("https://")
                    || (value.starts_with('/') && !value.starts_with("//"));
                if !allowed_start || value.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    return Err(
                        "must be an http(s) URL or a path starting with '/', without spaces"
                            .to_string(),
                    );
                }
            }
            SettingType::Number => {
                let number: f64 = value
                    .parse()
                    .ok()
                    .filter(|n: &f64| n.is_finite())
                    .ok_or_else(|| "must be a number".to_string())?;
                if let Some(min) = self.min.filter(|min| number < *min) {
                    return Err(format!("must be {} or more", min));
                }
                if let Some(max) = self.max.filter(|max| number > *max) {
                    return Err(format!("must be {} or less", max));
                }
            }
            SettingType::Boolean => {
                if value != "true" && value != "false" {
                    return Err("must be true or false".to_string());
                }
            }
            SettingType::Select => {
                if !self.options.iter().any(|o| o.value == value) {
                    return Err(format!(
                        "must be one of: {}",
                        self.options
                            .iter()
                            .map(|o| o.value.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
            SettingType::Color => {
                if !is_safe_css_color(value) {
                    return Err(
                        "must be a CSS color: #hex, rgb(), hsl(), var(--name) or a color name"
                            .to_string(),
                    );
                }
            }
        }
        Ok(())
    }
}

/// CSS にそのまま入れてよい色か（`#hex`・`rgb()` / `rgba()` / `hsl()` / `hsla()`・`var(--名前)`・色名）
pub fn is_safe_css_color(value: &str) -> bool {
    let v = value.trim();
    if let Some(hex) = v.strip_prefix('#') {
        matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
    } else if let Some(name) = v.strip_prefix("var(--").and_then(|r| r.strip_suffix(')')) {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    } else if ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .any(|f| v.starts_with(f))
    {
        v.ends_with(')')
            && v.matches('(').count() == 1
            && v.matches(')').count() == 1
            && v.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'(' | b')' | b',' | b'.' | b'%' | b' ' | b'/')
            })
    } else {
        !v.is_empty() && v.len() <= 20 && v.bytes().all(|b| b.is_ascii_alphabetic())
    }
}

/// ブロックの属性名に使える形式か（英字で始まり、英数字と `_` のみ、64 文字以内）
/// ブロック（または `list` の 1 項目）の入力欄の宣言を確かめる
fn validate_block_fields(
    block: &str,
    fields: &[BlockField],
    nested: bool,
) -> std::result::Result<(), String> {
    let mut names = std::collections::HashSet::new();
    for field in fields {
        if !is_valid_field_name(&field.name) {
            return Err(format!(
                "field {:?} of block {:?} is invalid (a letter, then letters, digits or '_')",
                field.name, block
            ));
        }
        if !names.insert(field.name.as_str()) {
            return Err(format!(
                "field {:?} of block {:?} is declared twice",
                field.name, block
            ));
        }
        if field.translatable
            && !matches!(
                field.field_type,
                BlockFieldType::String | BlockFieldType::Text
            )
        {
            return Err(format!(
                "field {:?} of block {:?} cannot be translatable (only string and text fields)",
                field.name, block
            ));
        }
        if field.field_type == BlockFieldType::Select && field.options.is_empty() {
            return Err(format!(
                "select field {:?} of block {:?} has no options",
                field.name, block
            ));
        }
        if field.field_type == BlockFieldType::List {
            if nested {
                return Err(format!(
                    "list field {:?} of block {:?} cannot be inside another list",
                    field.name, block
                ));
            }
            if field.fields.is_empty() {
                return Err(format!(
                    "list field {:?} of block {:?} has no `fields`",
                    field.name, block
                ));
            }
            if field
                .max_items
                .is_some_and(|n| n == 0 || n > MAX_LIST_ITEMS)
            {
                return Err(format!(
                    "max_items of list field {:?} of block {:?} must be 1 to {}",
                    field.name, block, MAX_LIST_ITEMS
                ));
            }
            validate_block_fields(block, &field.fields, true)?;
        } else if !field.fields.is_empty() || field.max_items.is_some() {
            return Err(format!(
                "field {:?} of block {:?}: `fields` and `max_items` are only for `list`",
                field.name, block
            ));
        }
    }
    Ok(())
}

fn is_valid_field_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphabetic()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// 作者情報（名前だけ、または名前・連絡先）。テーマの `ThemeAuthor` と同じ形式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum PackageAuthor {
    Simple(String),
    Detailed {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
}

/// プラグイン名に使える形式か（英小文字・数字で始まり、英小文字・数字・`-`・`_` のみ、64 文字以内）。
/// ディレクトリ名・設定値・ストアの識別子として、そのままパスや URL に使えることを保証する
pub fn is_valid_plugin_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

impl PluginManifest {
    /// カスタムブロックの宣言を確かめる: 名前の形式と重複、入力欄の名前・選択肢、
    /// ブロックがあれば `render-blocks` フックを宣言していること、`embed.frame_domains` がホスト名で、
    /// ブロックのあるプラグインのものであること
    pub fn validate_blocks(&self) -> std::result::Result<(), String> {
        if let Some(embed) = &self.capabilities.embed {
            if let Some(bad) = embed
                .frame_domains
                .iter()
                .find(|d| !is_valid_frame_domain(d))
            {
                return Err(format!(
                    "embed.frame_domains: {:?} is not a host name (e.g. \"player.vimeo.com\")",
                    bad
                ));
            }
            if !embed.frame_domains.is_empty() && self.blocks.is_empty() {
                return Err("embed.frame_domains is only for plugins with `blocks`".to_string());
            }
            if embed.site_domains && self.blocks.is_empty() {
                return Err("embed.site_domains is only for plugins with `blocks`".to_string());
            }
        }
        if self.blocks.is_empty() {
            return Ok(());
        }
        if !self.capabilities.hooks.iter().any(|h| h == "render-blocks") {
            return Err("plugins with `blocks` must list the `render-blocks` hook".to_string());
        }
        let mut names = std::collections::HashSet::new();
        for block in &self.blocks {
            if !is_valid_plugin_name(&block.name) {
                return Err(format!(
                    "block name {:?} is invalid (lowercase letters, digits, '-', '_')",
                    block.name
                ));
            }
            if !names.insert(block.name.as_str()) {
                return Err(format!("block {:?} is declared twice", block.name));
            }
            if block.label.is_empty() {
                return Err(format!("block {:?} has no label", block.name));
            }
            validate_block_fields(&block.name, &block.fields, false)?;
        }
        Ok(())
    }

    /// 設定項目の宣言を確かめる: キーの形式と重複、ラベル、`select` の選択肢、`number` の範囲、
    /// `default` が自分の検査を通ること
    pub fn validate_settings(&self) -> std::result::Result<(), String> {
        let mut keys = std::collections::HashSet::new();
        for setting in &self.settings {
            let key = &setting.key;
            if !is_valid_field_name(key) {
                return Err(format!(
                    "setting key {:?} is invalid (a letter, then letters, digits or '_')",
                    key
                ));
            }
            if !keys.insert(key.as_str()) {
                return Err(format!("setting {:?} is declared twice", key));
            }
            if setting.label.is_empty() {
                return Err(format!("setting {:?} has no label", key));
            }
            if setting.setting_type == SettingType::Select {
                if setting.options.is_empty() {
                    return Err(format!("select setting {:?} has no options", key));
                }
                let mut values = std::collections::HashSet::new();
                for option in &setting.options {
                    if option.value.is_empty() || !values.insert(option.value.as_str()) {
                        return Err(format!(
                            "select setting {:?} has an empty or repeated option value",
                            key
                        ));
                    }
                }
            }
            if let (Some(min), Some(max)) = (setting.min, setting.max) {
                if min > max {
                    return Err(format!("setting {:?} has min greater than max", key));
                }
            }
            if let Some(default) = setting.default_text() {
                setting
                    .validate_value(&default)
                    .map_err(|e| format!("default of setting {:?} {}", key, e))?;
            }
        }
        Ok(())
    }

    /// 保存しようとしている設定値のうち、宣言のある項目の誤り（`(キー, 理由)`）。宣言のないキーは検査しない
    pub fn invalid_setting_values(
        &self,
        values: &std::collections::HashMap<String, String>,
    ) -> Vec<(String, String)> {
        let mut errors: Vec<(String, String)> = self
            .settings
            .iter()
            .filter_map(|setting| {
                let value = values.get(&setting.key)?;
                setting
                    .validate_value(value)
                    .err()
                    .map(|reason| (setting.key.clone(), reason))
            })
            .collect();
        errors.sort();
        errors
    }

    /// CSP ホスト宣言を確かめる: 各ディレクティブのドメインが有効なホスト名であること
    pub fn validate_csp(&self) -> std::result::Result<(), String> {
        if let Some(csp) = &self.capabilities.csp {
            let check = |domains: &[String], directive: &str| -> std::result::Result<(), String> {
                for d in domains {
                    if !is_valid_csp_domain(d) {
                        return Err(format!(
                            "capabilities.csp.{}: {:?} is not a host name (e.g. \"pagead2.googlesyndication.com\")",
                            directive, d
                        ));
                    }
                }
                Ok(())
            };
            check(&csp.script_domains, "script_domains")?;
            check(&csp.frame_domains, "frame_domains")?;
            check(&csp.connect_domains, "connect_domains")?;
            check(&csp.style_domains, "style_domains")?;
            check(&csp.img_domains, "img_domains")?;
        }
        Ok(())
    }

    /// `on-render-page` で受け取る宣言的クエリの名前（`capabilities.render_page.queries`）
    pub fn render_page_queries(&self) -> &[String] {
        self.capabilities
            .render_page
            .as_ref()
            .map(|r| r.queries.as_slice())
            .unwrap_or(&[])
    }

    /// `render_page.input` を確かめる: 書けるフィールド名だけであること。
    /// `render_page.queries` の名前はクエリ名の形（英小文字・数字・`_`）で、多すぎないこと
    pub fn validate_render_page(&self) -> std::result::Result<(), String> {
        let queries = self.render_page_queries();
        if queries.len() > 32 {
            return Err("capabilities.render_page.queries: at most 32 names".to_string());
        }
        if let Some(bad) = queries.iter().find(|n| {
            let mut chars = n.chars();
            !(matches!(chars.next(), Some('a'..='z'))
                && n.len() <= 64
                && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_')))
        }) {
            return Err(format!(
                "capabilities.render_page.queries: {bad:?} is not a query name (lowercase letters, digits and '_')"
            ));
        }
        let Some(input) = self
            .capabilities
            .render_page
            .as_ref()
            .and_then(|r| r.input.as_ref())
        else {
            return Ok(());
        };
        match input
            .iter()
            .find(|f| !RENDER_PAGE_INPUT_FIELDS.contains(&f.as_str()))
        {
            Some(unknown) => Err(format!(
                "capabilities.render_page.input: {:?} is not one of {}",
                unknown,
                RENDER_PAGE_INPUT_FIELDS.join(", ")
            )),
            None => Ok(()),
        }
    }

    /// `on-render-page` で `field`（[`RENDER_PAGE_INPUT_FIELDS`] の 1 つ）をプラグインへ渡すか
    pub fn wants_render_input(&self, field: &str) -> bool {
        match self
            .capabilities
            .render_page
            .as_ref()
            .and_then(|r| r.input.as_ref())
        {
            Some(input) => input.iter().any(|f| f == field),
            None => true,
        }
    }

    /// CSP の `script-src` に足すホスト一覧（`capabilities.csp.script_domains`）
    pub fn csp_script_domains(&self) -> &[String] {
        self.capabilities
            .csp
            .as_ref()
            .map(|c| c.script_domains.as_slice())
            .unwrap_or(&[])
    }

    /// CSP の `frame-src` に足すホスト一覧（`capabilities.csp.frame_domains`）
    pub fn csp_frame_domains(&self) -> &[String] {
        self.capabilities
            .csp
            .as_ref()
            .map(|c| c.frame_domains.as_slice())
            .unwrap_or(&[])
    }

    /// CSP の `connect-src` に足すホスト一覧（`capabilities.csp.connect_domains`）
    pub fn csp_connect_domains(&self) -> &[String] {
        self.capabilities
            .csp
            .as_ref()
            .map(|c| c.connect_domains.as_slice())
            .unwrap_or(&[])
    }

    /// CSP の `style-src` に足すホスト一覧（`capabilities.csp.style_domains`）
    pub fn csp_style_domains(&self) -> &[String] {
        self.capabilities
            .csp
            .as_ref()
            .map(|c| c.style_domains.as_slice())
            .unwrap_or(&[])
    }

    /// CSP の `img-src` に足すホスト一覧（`capabilities.csp.img_domains`）
    pub fn csp_img_domains(&self) -> &[String] {
        self.capabilities
            .csp
            .as_ref()
            .map(|c| c.img_domains.as_slice())
            .unwrap_or(&[])
    }

    /// カスタムブロックに埋め込める `<iframe>` の配信元（`embed.frame_domains`）
    pub fn frame_domains(&self) -> &[String] {
        self.capabilities
            .embed
            .as_ref()
            .map(|e| e.frame_domains.as_slice())
            .unwrap_or(&[])
    }

    /// サイトの管理者が許可したホストの `<iframe>` も受け入れるか（`capabilities.embed.site_domains`）
    pub fn accepts_site_frame_domains(&self) -> bool {
        self.capabilities
            .embed
            .as_ref()
            .is_some_and(|e| e.site_domains)
    }

    /// 本文に保存するブロック名（`<プラグイン名>/<ブロック名>`）がこのプラグインのブロックか
    pub fn declares_block(&self, full_name: &str) -> bool {
        full_name
            .strip_prefix(self.name.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|block| self.blocks.iter().any(|b| b.name == block))
    }

    /// Parses `plugin.manifest.json`, filling every `resource_limits` field the manifest omits
    /// (or the whole section) from `defaults` (the server's `[runtime].default_*` settings)
    pub fn from_json_with_defaults(
        json: &str,
        defaults: &PluginResourceLimits,
    ) -> serde_json::Result<Self> {
        let mut value: serde_json::Value = serde_json::from_str(json)?;
        if let Some(manifest) = value.as_object_mut() {
            let limits = manifest
                .entry("resource_limits")
                .or_insert_with(|| serde_json::json!({}));
            if limits.is_null() {
                *limits = serde_json::json!({});
            }
            if let (Some(limits), serde_json::Value::Object(defaults)) =
                (limits.as_object_mut(), serde_json::to_value(defaults)?)
            {
                for (key, default) in defaults {
                    limits.entry(key).or_insert(default);
                }
            }
        }
        serde_json::from_value(value)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginCapabilities {
    #[serde(default)]
    pub network: Option<NetworkCapability>,
    #[serde(default)]
    pub storage: Option<StorageCapability>,
    #[serde(default)]
    pub hooks: Vec<String>,
    /// カスタムブロックに埋め込める外部のページ（動画のプレーヤーなど）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed: Option<EmbedCapability>,
    /// プラグインが外部リソース（広告・ウィジェット等）のために要求する CSP (Content Security Policy) ホスト宣言
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<CspCapability>,
    /// `on-render-page` に渡すコンテキストの絞り込み。無ければ従来どおり全フィールドを渡す
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_page: Option<RenderPageCapability>,
    /// インラインのスクリプト（`PageRenderContext.scripts` の `inline`）を公開ページに足す。宣言が無いと、
    /// ホストはインラインのスクリプトを捨てる（最小権限。docs/csp.md の 4）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inline_scripts: bool,
    /// このサイトのパスのスクリプト（`PageRenderContext.scripts` の `external` で `/` から始まる URL。
    /// プラグインが同梱した `/plugins/<自分>/assets/` の JS など）を公開ページに足す。宣言が無いと、
    /// ホストはそのスクリプトを捨てる。ほかのプラグインのアセット（`/plugins/<別の名前>/`）は宣言があっても読めない
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_scripts: bool,
    /// `translate` フックが訳せる言語（docs/i18n.md の 6）。無ければ制限なし
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate: Option<TranslateCapability>,
}

/// `translate` フックの対応言語の宣言。サーバーは、言語の組が対応外なら呼ばずに断る
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslateCapability {
    /// 原文として受け付ける言語（BCP 47。空なら制限なし）
    #[serde(default)]
    pub source_languages: Vec<String>,
    /// 訳せる言語（空なら制限なし）
    #[serde(default)]
    pub target_languages: Vec<String>,
}

impl TranslateCapability {
    /// `source` から `target` へ訳せるか。言語は大小文字と `-`/`_` の違いを無視して、
    /// 先頭の言語コード（`en-US` は `en`）でも照合する
    pub fn supports(&self, source: &str, target: &str) -> bool {
        fn matches(list: &[String], locale: &str) -> bool {
            let norm = |s: &str| s.trim().to_ascii_lowercase().replace('_', "-");
            let locale = norm(locale);
            let primary = locale.split('-').next().unwrap_or("").to_string();
            list.is_empty()
                || list.iter().any(|l| {
                    let l = norm(l);
                    l == locale || l == primary
                })
        }
        matches(&self.source_languages, source) && matches(&self.target_languages, target)
    }
}

/// `on-render-page` の入力の宣言。Wasm への書き込み・JSON の読み書きは渡す量に比例するので、
/// 使わない重いフィールドを渡さないための宣言
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RenderPageCapability {
    /// 渡してほしい重いフィールド（[`RENDER_PAGE_INPUT_FIELDS`] のうち）。ここに無いものは
    /// 空の値（`""`・`{}`・`[]`・省略）で渡され、プラグインが返しても反映されない。
    /// 省略すると全部を渡す。`[]` は 1 つも要らない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Vec<String>>,
    /// 受け取りたい宣言的クエリの名前（`queries/<name>.yaml`。docs/queries.md）。書いた名前の結果だけが
    /// `PageRenderContext.queries` に入り、書かなければ空。読み取り専用（返した値は反映されない）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queries: Vec<String>,
}

/// `render_page.input` に書ける重いフィールド名（`PageRenderContext` のフィールド）
pub const RENDER_PAGE_INPUT_FIELDS: [&str; 8] = [
    "content_html",
    "fields",
    "relations",
    "items",
    "related_articles",
    "prev_article",
    "next_article",
    "comments",
];

/// カスタムブロック（`render-blocks`）の HTML に残せる `<iframe>` の配信元。
/// 宣言したホストの `https://` の `<iframe>` だけがサニタイズで残り、CSP の `frame-src` に足される
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbedCapability {
    /// ホスト名（例: `www.youtube-nocookie.com`）。完全一致のみ（サブドメインは含まない）
    #[serde(default)]
    pub frame_domains: Vec<String>,
    /// `true` なら、サイトの管理者が許可したホスト（`[embed].frame_domains` と Admin Studio の
    /// **Settings › Headers**）の `<iframe>` も、このプラグインのブロックに残す。どのホストを許すかは
    /// プラグインではなく管理者が決める（汎用の埋め込みブロック向け）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub site_domains: bool,
}

/// `embed.frame_domains` に書けるホスト名か（英小文字・数字・`-` のラベルを `.` でつないだもの。
/// ラベルは 2 つ以上、ワイルドカード・ポート・スキーム・パスは不可）
pub fn is_valid_frame_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    host.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// CSP (Content Security Policy) に書けるホスト名か（`is_valid_frame_domain` と同等）
pub fn is_valid_csp_domain(host: &str) -> bool {
    is_valid_frame_domain(host)
}

/// プラグインが要求する CSP (Content Security Policy) のディレクティブ別ホスト一覧
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CspCapability {
    /// `script-src` に足すホスト名
    #[serde(default)]
    pub script_domains: Vec<String>,
    /// `frame-src` に足すホスト名
    #[serde(default)]
    pub frame_domains: Vec<String>,
    /// `connect-src` に足すホスト名
    #[serde(default)]
    pub connect_domains: Vec<String>,
    /// `style-src` に足すホスト名
    #[serde(default)]
    pub style_domains: Vec<String>,
    /// `img-src` に足すホスト名
    #[serde(default)]
    pub img_domains: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkCapability {
    #[serde(default)]
    pub allowed_domains: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageCapability {
    pub kv_namespace: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginResourceLimits {
    pub max_memory_mb: u32,
    pub max_fuel_units: u64,
    pub execution_timeout_ms: u64,
}

impl Default for PluginResourceLimits {
    fn default() -> Self {
        Self {
            max_memory_mb: 16,
            max_fuel_units: 100_000_000,
            execution_timeout_ms: 250,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: PluginResourceLimits = PluginResourceLimits {
        max_memory_mb: 32,
        max_fuel_units: 5_000,
        execution_timeout_ms: 500,
    };

    fn parse(resource_limits: &str) -> PluginResourceLimits {
        let json = format!(
            r#"{{"name": "p", "version": "1.0.0", "entrypoint": "plugin.wasm"{}}}"#,
            resource_limits
        );
        PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
            .unwrap()
            .resource_limits
    }

    #[test]
    fn test_store_metadata_is_optional() {
        let manifest = PluginManifest::from_json_with_defaults(
            r#"{"name": "p", "version": "1.0.0", "entrypoint": "plugin.wasm"}"#,
            &DEFAULTS,
        )
        .unwrap();
        assert_eq!(manifest.display_name, None);
        assert_eq!(manifest.description, "");
        assert!(manifest.tags.is_empty());

        let manifest = PluginManifest::from_json_with_defaults(
            r#"{"name": "slack-notifier", "version": "1.0.0", "entrypoint": "plugin.wasm",
                "display_name": "Slack Notifier", "author": {"name": "Aegis", "url": "https://aegiscms.dev"},
                "license": "MIT", "tags": ["notification"], "min_aegis_version": "0.1.0"}"#,
            &DEFAULTS,
        )
        .unwrap();
        assert_eq!(manifest.display_name.as_deref(), Some("Slack Notifier"));
        assert_eq!(
            manifest.author,
            Some(PackageAuthor::Detailed {
                name: "Aegis".to_string(),
                email: None,
                url: Some("https://aegiscms.dev".to_string()),
            })
        );
    }

    #[test]
    fn test_plugin_name_validation() {
        for valid in ["slack-notifier", "seo_tools", "2fa", "a"] {
            assert!(is_valid_plugin_name(valid), "{}", valid);
        }
        for invalid in [
            "",
            "Slack",
            "-x",
            "_x",
            "a/b",
            "../x",
            "a.b",
            "a b",
            &"a".repeat(65),
        ] {
            assert!(!is_valid_plugin_name(invalid), "{}", invalid);
        }
    }

    #[test]
    fn test_missing_resource_limits_use_the_runtime_defaults() {
        let limits = parse("");
        assert_eq!(limits.max_memory_mb, 32);
        assert_eq!(limits.max_fuel_units, 5_000);
        assert_eq!(limits.execution_timeout_ms, 500);

        let limits = parse(r#", "resource_limits": null"#);
        assert_eq!(limits.max_fuel_units, 5_000);
    }

    #[test]
    fn test_partial_resource_limits_keep_the_manifest_values() {
        let limits = parse(r#", "resource_limits": {"max_memory_mb": 8}"#);
        assert_eq!(limits.max_memory_mb, 8);
        assert_eq!(limits.max_fuel_units, 5_000);
        assert_eq!(limits.execution_timeout_ms, 500);

        let limits = parse(
            r#", "resource_limits": {"max_memory_mb": 4, "max_fuel_units": 7, "execution_timeout_ms": 9}"#,
        );
        assert_eq!(
            (
                limits.max_memory_mb,
                limits.max_fuel_units,
                limits.execution_timeout_ms
            ),
            (4, 7, 9)
        );
    }

    fn manifest_with_blocks(
        blocks: &str,
        hooks: &str,
    ) -> std::result::Result<PluginManifest, String> {
        let json = format!(
            r#"{{"name": "cards", "version": "1.0.0", "entrypoint": "plugin.wasm",
                "capabilities": {{"hooks": [{}]}}, "blocks": {}}}"#,
            hooks, blocks
        );
        let manifest =
            PluginManifest::from_json_with_defaults(&json, &DEFAULTS).map_err(|e| e.to_string())?;
        manifest.validate_blocks().map(|_| manifest)
    }

    #[test]
    fn test_block_declarations() {
        let manifest = manifest_with_blocks(
            r#"[{"name": "link-card", "label": {"en": "Link card", "ja": "リンクカード"},
                 "fields": [
                   {"name": "url", "type": "url", "label": "URL", "required": true},
                   {"name": "style", "type": "select", "label": "Style", "default": "plain",
                    "options": [{"value": "plain", "label": "Plain"}]}
                 ]}]"#,
            r#""render-blocks""#,
        )
        .unwrap();
        assert_eq!(
            manifest.blocks[0].fields[1].field_type,
            BlockFieldType::Select
        );
        assert!(manifest.declares_block("cards/link-card"));
        assert!(!manifest.declares_block("cards/other"));
        assert!(!manifest.declares_block("other/link-card"));
        assert!(!manifest.declares_block("cardslink-card"));

        // ブロックの無いプラグインは今までどおり
        assert!(manifest_with_blocks("[]", "").is_ok());
    }

    #[test]
    fn test_list_fields() {
        let ok = manifest_with_blocks(
            r#"[{"name": "faq", "label": "FAQ", "fields": [
                 {"name": "items", "type": "list", "label": "Items", "max_items": 20,
                  "fields": [
                    {"name": "q", "type": "string", "label": "Q", "required": true},
                    {"name": "a", "type": "text", "label": "A"}
                 ]}]}]"#,
            r#""render-blocks""#,
        )
        .unwrap();
        let list = &ok.blocks[0].fields[0];
        assert_eq!(list.field_type, BlockFieldType::List);
        assert_eq!(list.fields.len(), 2);
        assert_eq!(list.max_items, Some(20));
        // 項目の入力欄は API にもそのまま出る（空なら出さない）
        let json = serde_json::to_string(&ok.blocks[0]).unwrap();
        assert!(json.contains(r#""max_items":20"#));
        assert!(!serde_json::to_string(&BlockField {
            fields: vec![],
            max_items: None,
            translatable: false,
            ..list.clone()
        })
        .unwrap()
        .contains("max_items"));

        let bad = |field: &str| {
            manifest_with_blocks(
                &format!(r#"[{{"name": "a", "label": "A", "fields": [{}]}}]"#, field),
                r#""render-blocks""#,
            )
            .unwrap_err()
        };
        let sub = r#"{"name": "q", "type": "string", "label": "Q"}"#;
        assert!(bad(r#"{"name": "i", "type": "list", "label": "I"}"#).contains("no `fields`"));
        assert!(bad(&format!(
            r#"{{"name": "i", "type": "list", "label": "I", "fields": [{{"name": "j", "type": "list", "label": "J", "fields": [{}]}}]}}"#,
            sub
        ))
        .contains("inside another list"));
        assert!(bad(&format!(
            r#"{{"name": "i", "type": "list", "label": "I", "max_items": 0, "fields": [{}]}}"#,
            sub
        ))
        .contains("max_items"));
        assert!(bad(&format!(
            r#"{{"name": "i", "type": "list", "label": "I", "max_items": 101, "fields": [{}]}}"#,
            sub
        ))
        .contains("max_items"));
        assert!(bad(&format!(
            r#"{{"name": "i", "type": "list", "label": "I", "fields": [{}, {}]}}"#,
            sub, sub
        ))
        .contains("twice"));
        assert!(bad(
            r#"{"name": "i", "type": "list", "label": "I", "fields": [{"name": "s", "type": "select", "label": "S"}]}"#
        )
        .contains("no options"));
        // `fields` は list 以外には置けない
        assert!(bad(&format!(
            r#"{{"name": "i", "type": "string", "label": "I", "fields": [{}]}}"#,
            sub
        ))
        .contains("only for `list`"));
    }

    #[test]
    fn test_invalid_block_declarations() {
        let block = |b: &str| manifest_with_blocks(&format!("[{}]", b), r#""render-blocks""#);
        // フックの宣言が無い
        assert!(manifest_with_blocks(r#"[{"name": "a", "label": "A"}]"#, "").is_err());
        for invalid in [
            r#"{"name": "Bad/Name", "label": "A"}"#,
            r#"{"name": "a", "label": ""}"#,
            r#"{"name": "a", "label": "A", "fields": [{"name": "1x", "type": "string", "label": "X"}]}"#,
            r#"{"name": "a", "label": "A", "fields": [{"name": "x", "type": "select", "label": "X"}]}"#,
            r#"{"name": "a", "label": "A", "fields": [{"name": "x", "type": "string", "label": "X"}, {"name": "x", "type": "text", "label": "Y"}]}"#,
        ] {
            assert!(block(invalid).is_err(), "{}", invalid);
        }
        assert!(manifest_with_blocks(
            r#"[{"name": "a", "label": "A"}, {"name": "a", "label": "B"}]"#,
            r#""render-blocks""#
        )
        .is_err());
        // 知らない入力欄の種類は読めない
        assert!(block(r#"{"name": "a", "label": "A", "fields": [{"name": "x", "type": "color", "label": "X"}]}"#).is_err());
    }

    #[test]
    fn test_embed_frame_domains() {
        let with_embed = |domains: &str, blocks: &str| {
            let json = format!(
                r#"{{"name": "video", "version": "1.0.0", "entrypoint": "plugin.wasm",
                    "capabilities": {{"hooks": ["render-blocks"], "embed": {{"frame_domains": {}}}}},
                    "blocks": {}}}"#,
                domains, blocks
            );
            let manifest = PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
                .map_err(|e| e.to_string())?;
            manifest.validate_blocks().map(|_| manifest)
        };
        let block = r#"[{"name": "video", "label": "Video"}]"#;
        let manifest =
            with_embed(r#"["www.youtube-nocookie.com", "player.vimeo.com"]"#, block).unwrap();
        assert_eq!(
            manifest.frame_domains(),
            ["www.youtube-nocookie.com", "player.vimeo.com"]
        );
        for bad in [
            r#"["https://www.youtube.com"]"#,
            r#"["*.youtube.com"]"#,
            r#"["youtube"]"#,
            r#"["YouTube.com"]"#,
            r#"["a.com:443"]"#,
            r#"["a.com/embed"]"#,
            r#"["-a.com"]"#,
        ] {
            assert!(with_embed(bad, block).is_err(), "{}", bad);
        }
        // ブロックの無いプラグインには宣言できない
        assert!(with_embed(r#"["a.com"]"#, "[]").is_err());
        assert!(!manifest.accepts_site_frame_domains());
        // 宣言しなければ何も許さない
        let plain =
            manifest_with_blocks(r#"[{"name": "a", "label": "A"}]"#, r#""render-blocks""#).unwrap();
        assert!(plain.frame_domains().is_empty());
    }

    #[test]
    fn test_embed_site_domains() {
        let parse = |embed: &str, blocks: &str| {
            let json = format!(
                r#"{{"name": "frames", "version": "1.0.0", "entrypoint": "plugin.wasm",
                    "capabilities": {{"hooks": ["render-blocks"], "embed": {}}},
                    "blocks": {}}}"#,
                embed, blocks
            );
            let manifest = PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
                .map_err(|e| e.to_string())?;
            manifest.validate_blocks().map(|_| manifest)
        };
        let block = r#"[{"name": "iframe", "label": "Frame"}]"#;
        let manifest = parse(r#"{"site_domains": true}"#, block).unwrap();
        assert!(manifest.accepts_site_frame_domains());
        assert!(manifest.frame_domains().is_empty());
        // ブロックの無いプラグインには宣言できない
        assert!(parse(r#"{"site_domains": true}"#, "[]").is_err());
        // 書かなければ受け入れない
        assert!(!parse(r#"{"frame_domains": ["a.com"]}"#, block)
            .unwrap()
            .accepts_site_frame_domains());
    }

    #[test]
    fn test_render_page_queries_capability() {
        let parse = |render_page_json: &str| {
            let json = format!(
                r#"{{"name": "stats", "version": "1.0.0", "entrypoint": "plugin.wasm",
                    "capabilities": {{"render_page": {}}}}}"#,
                render_page_json
            );
            let manifest = PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
                .map_err(|e| e.to_string())?;
            manifest.validate_render_page().map(|_| manifest)
        };
        // 宣言しなければ空
        assert!(parse("{}").unwrap().render_page_queries().is_empty());
        let ok = parse(r#"{"queries": ["by_brand", "case_count"]}"#).unwrap();
        assert_eq!(ok.render_page_queries(), ["by_brand", "case_count"]);
        // `input` とは独立（重いフィールドの絞り込みに影響しない）
        assert!(ok.wants_render_input("content_html"));
        for bad in [r#"["Bad-Name"]"#, r#"["1abc"]"#, r#"[""]"#, r#"["a b"]"#] {
            let err = parse(&format!(r#"{{"queries": {bad}}}"#)).unwrap_err();
            assert!(err.contains("is not a query name"), "{bad}: {err}");
        }
        let many = format!(
            r#"{{"queries": [{}]}}"#,
            (0..33)
                .map(|i| format!("\"q{i}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(parse(&many).unwrap_err().contains("at most 32"));
    }

    #[test]
    fn test_render_page_input_capability() {
        let parse = |render_page_json: &str| {
            let json = format!(
                r#"{{"name": "toc", "version": "1.0.0", "entrypoint": "plugin.wasm",
                    "capabilities": {{"render_page": {}}}}}"#,
                render_page_json
            );
            let manifest = PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
                .map_err(|e| e.to_string())?;
            manifest.validate_render_page().map(|_| manifest)
        };
        // 宣言したものだけ渡す
        let some = parse(r#"{"input": ["content_html", "fields"]}"#).unwrap();
        assert!(some.wants_render_input("content_html"));
        assert!(some.wants_render_input("fields"));
        assert!(!some.wants_render_input("items"));
        // 空の宣言は 1 つも渡さない。`input` を省略すると全部渡す
        assert!(!parse(r#"{"input": []}"#)
            .unwrap()
            .wants_render_input("content_html"));
        assert!(parse("{}").unwrap().wants_render_input("items"));
        // 宣言が無いプラグインは従来どおり全部
        assert!(PluginManifest::default().wants_render_input("content_html"));
        // 書けない名前はエラー
        assert!(parse(r#"{"input": ["content_html", "title"]}"#).is_err());
    }

    #[test]
    fn test_csp_capability() {
        let parse_csp = |csp_json: &str| {
            let json = format!(
                r#"{{"name": "ad-plugin", "version": "1.0.0", "entrypoint": "plugin.wasm",
                    "capabilities": {{"csp": {}}}}}"#,
                csp_json
            );
            let manifest = PluginManifest::from_json_with_defaults(&json, &DEFAULTS)
                .map_err(|e| e.to_string())?;
            manifest.validate_csp().map(|_| manifest)
        };
        let valid = parse_csp(
            r#"{"script_domains": ["pagead2.googlesyndication.com"],
                "frame_domains": ["googleads.g.doubleclick.net"],
                "connect_domains": ["pagead2.googlesyndication.com", "ep2.adtrafficquality.google"]}"#,
        )
        .unwrap();
        assert_eq!(
            valid.csp_script_domains(),
            ["pagead2.googlesyndication.com"]
        );
        assert_eq!(valid.csp_frame_domains(), ["googleads.g.doubleclick.net"]);
        assert_eq!(
            valid.csp_connect_domains(),
            [
                "pagead2.googlesyndication.com",
                "ep2.adtrafficquality.google"
            ]
        );
        assert!(valid.csp_style_domains().is_empty());
        assert!(valid.csp_img_domains().is_empty());

        for bad in [
            r#"{"script_domains": ["https://pagead2.googlesyndication.com"]}"#,
            r#"{"frame_domains": ["*.doubleclick.net"]}"#,
            r#"{"connect_domains": ["google:8080"]}"#,
            r#"{"style_domains": ["-bad.com"]}"#,
        ] {
            assert!(parse_csp(bad).is_err(), "{}", bad);
        }
    }

    fn manifest_with_settings(settings: &str) -> std::result::Result<PluginManifest, String> {
        let json = format!(
            r#"{{"name": "tweaks", "version": "1.0.0", "entrypoint": "plugin.wasm",
                "settings": {}}}"#,
            settings
        );
        let manifest =
            PluginManifest::from_json_with_defaults(&json, &DEFAULTS).map_err(|e| e.to_string())?;
        manifest.validate_settings().map(|_| manifest)
    }

    const ALL_TYPES: &str = r#"[
        {"key": "title", "type": "string", "label": "Title", "default": "Hello", "max_length": 10},
        {"key": "note", "type": "text", "label": {"en": "Note", "ja": "メモ"}},
        {"key": "link", "type": "url", "label": "Link"},
        {"key": "offset", "type": "number", "label": "Offset", "min": 0, "max": 400, "default": 96},
        {"key": "enabled", "type": "boolean", "label": "On", "default": true},
        {"key": "side", "type": "select", "label": "Side", "default": "right",
         "options": [{"value": "right", "label": "Right"}, {"value": "left", "label": "Left"}]},
        {"key": "accent", "type": "color", "label": "Accent", "description": "Highlight color"}
    ]"#;

    #[test]
    fn test_setting_declarations_and_defaults() {
        let manifest = manifest_with_settings(ALL_TYPES).unwrap();
        assert_eq!(manifest.settings.len(), 7);
        assert_eq!(manifest.settings[3].default_text().as_deref(), Some("96"));
        assert_eq!(manifest.settings[4].default_text().as_deref(), Some("true"));
        assert_eq!(manifest.settings[6].default_text(), None);
        // 宣言の無いプラグインは今までどおり、JSON に出さない
        let plain = manifest_with_settings("[]").unwrap();
        assert!(!serde_json::to_string(&plain).unwrap().contains("settings"));
    }

    #[test]
    fn test_invalid_setting_declarations() {
        let bad = |s: &str| manifest_with_settings(s).unwrap_err();
        assert!(bad(r#"[{"key": "1a", "type": "string", "label": "A"}]"#).contains("invalid"));
        assert!(bad(r#"[{"key": "a-b", "type": "string", "label": "A"}]"#).contains("invalid"));
        assert!(bad(
            r#"[{"key": "a", "type": "string", "label": "A"}, {"key": "a", "type": "text", "label": "B"}]"#
        )
        .contains("twice"));
        assert!(bad(r#"[{"key": "a", "type": "string", "label": ""}]"#).contains("no label"));
        assert!(bad(r#"[{"key": "a", "type": "select", "label": "A"}]"#).contains("no options"));
        assert!(bad(r#"[{"key": "a", "type": "select", "label": "A",
                 "options": [{"value": "x", "label": "X"}, {"value": "x", "label": "Y"}]}]"#)
        .contains("repeated"));
        assert!(
            bad(r#"[{"key": "a", "type": "number", "label": "A", "min": 5, "max": 1}]"#)
                .contains("min greater than max")
        );
        // 既定値は自分の検査を通ること
        assert!(
            bad(r#"[{"key": "a", "type": "number", "label": "A", "max": 5, "default": 9}]"#)
                .contains("default of setting")
        );
        assert!(
            bad(r#"[{"key": "a", "type": "color", "label": "A", "default": "red;"}]"#)
                .contains("default of setting")
        );
        assert!(bad(r#"[{"key": "a", "type": "nope", "label": "A"}]"#).contains("unknown variant"));
    }

    #[test]
    fn test_setting_values_are_checked_by_type() {
        let manifest = manifest_with_settings(ALL_TYPES).unwrap();
        let check = |key: &str, value: &str| {
            manifest
                .settings
                .iter()
                .find(|s| s.key == key)
                .unwrap()
                .validate_value(value)
        };
        // 空文字は「未設定」
        for key in ["title", "offset", "enabled", "side", "accent", "link"] {
            assert!(check(key, "").is_ok(), "{}", key);
        }
        assert!(check("title", "short").is_ok());
        assert!(check("title", "longer than ten").is_err());
        assert!(check("title", "a\nb").is_err());
        assert!(check("note", "a\nb").is_ok());
        assert!(check("note", "a\u{0}b").is_err());
        assert!(check("link", "https://example.com/a?b=1").is_ok());
        assert!(check("link", "/contact").is_ok());
        for bad in [
            "//evil.example",
            "javascript:alert(1)",
            "ftp://x",
            "https://a b",
            "example.com",
        ] {
            assert!(check("link", bad).is_err(), "{}", bad);
        }
        assert!(check("offset", "0").is_ok());
        assert!(check("offset", "399.5").is_ok());
        for bad in ["-1", "401", "abc", "NaN", "inf"] {
            assert!(check("offset", bad).is_err(), "{}", bad);
        }
        assert!(check("enabled", "true").is_ok());
        assert!(check("enabled", "yes").is_err());
        assert!(check("side", "left").is_ok());
        assert!(check("side", "top").unwrap_err().contains("right, left"));
        assert!(check("accent", "#e11d48").is_ok());
        assert!(check("accent", "var(--accent)").is_ok());
        assert!(check("accent", "red;} body{display:none").is_err());
    }

    #[test]
    fn test_invalid_setting_values_ignores_undeclared_keys() {
        let manifest = manifest_with_settings(ALL_TYPES).unwrap();
        let values: std::collections::HashMap<String, String> = [
            ("offset", "999"),
            ("side", "top"),
            ("title", "ok"),
            ("legacy_key", "anything goes"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let errors = manifest.invalid_setting_values(&values);
        assert_eq!(
            errors.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
            ["offset", "side"]
        );
    }
}
