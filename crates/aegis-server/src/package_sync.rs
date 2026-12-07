//! 複数台で動かすとき（`[cache].backend = "redis"`）の、プラグイン・テーマの配布。
//! Admin Studio から入れた ZIP を DB（`_aegis_packages`）に保存し、各サーバーは知らせを受けたときと
//! 起動時に、自分の `plugins_dir` / `themes_dir` に取り込む。1 台構成では何もしない
//! （手でディレクトリを消せば無くなる、という今までの動きのまま）

use std::path::{Path, PathBuf};

use aegis_db::{DatabaseAdapter, PackageRecord};
use aegis_runtime::WasmPluginLoader;
use sha2::{Digest, Sha256};

use crate::config::AegisConfig;
use crate::handlers::package_dir::replace_package_dir;
use crate::state::AppState;
use crate::store::InstallError;

pub const PLUGIN: &str = "plugin";
pub const THEME: &str = "theme";

/// 配れる ZIP の大きさ（MySQL の `MEDIUMBLOB` に入る大きさ）
const MAX_PACKAGE_BYTES: usize = 16 * 1024 * 1024 - 1;

/// 取り込んだ ZIP の SHA-256 を置くファイル。パッケージの中身（署名の対象）には足さず、隣に置く
fn marker_path(packages_dir: &Path, name: &str) -> PathBuf {
    packages_dir.join(format!(".{name}.package-sha256"))
}

fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// このサーバーに入れる前に呼ぶ。複数台なら ZIP を DB に保存して、その SHA-256 を返す
pub async fn record(
    state: &AppState,
    kind: &str,
    name: &str,
    data: &[u8],
) -> Result<Option<String>, InstallError> {
    if !state.bus.reaches_other_servers() {
        return Ok(None);
    }
    if data.len() > MAX_PACKAGE_BYTES {
        return Err(InstallError::Invalid(format!(
            "The package is larger than {MAX_PACKAGE_BYTES} bytes, the limit when running several servers"
        )));
    }
    let record = PackageRecord {
        kind: kind.to_string(),
        name: name.to_string(),
        sha256: digest(data),
    };
    state.db.save_package(&record, data).await.map_err(|e| {
        InstallError::Internal(format!(
            "Failed to save the package for the other servers: {e}"
        ))
    })?;
    Ok(Some(record.sha256))
}

/// このサーバーに入れ終えたことを残す（書けなくても、次の同期で入れ直すだけ）
pub fn mark(packages_dir: &Path, name: &str, sha256: &str) {
    if let Err(e) = std::fs::write(marker_path(packages_dir, name), sha256) {
        tracing::warn!("Could not remember the installed package '{name}': {e}");
    }
}

/// DB にあって、このサーバーに無い（古い）パッケージを取り込み、取り込んだものを返す。
/// 失敗したものはログに残して、ほかを続ける
pub async fn apply(db: &dyn DatabaseAdapter, config: &AegisConfig) -> Vec<PackageRecord> {
    let records = match db.list_packages().await {
        Ok(records) => records,
        Err(e) => {
            tracing::warn!("Could not read the installed packages: {e}");
            return Vec::new();
        }
    };
    let mut applied = Vec::new();
    for record in records {
        let packages_dir = match record.kind.as_str() {
            PLUGIN => &config.paths.plugins_dir,
            THEME => &config.paths.themes_dir,
            _ => continue,
        };
        // 名前はパスの一部になる
        if record.name.starts_with('.') || record.name.contains(['/', '\\', ':']) {
            tracing::warn!("Ignoring a package with an invalid name: {:?}", record.name);
            continue;
        }
        let installed = std::fs::read_to_string(marker_path(packages_dir, &record.name))
            .is_ok_and(|sha| sha == record.sha256)
            && packages_dir.join(&record.name).is_dir();
        if installed {
            continue;
        }
        match install(db, config, packages_dir, &record).await {
            Ok(()) => {
                tracing::info!(
                    "Installed the {} '{}' from the database",
                    record.kind,
                    record.name
                );
                applied.push(record);
            }
            Err(e) => tracing::error!(
                "Could not install the {} '{}' from the database: {e}",
                record.kind,
                record.name
            ),
        }
    }
    applied
}

async fn install(
    db: &dyn DatabaseAdapter,
    config: &AegisConfig,
    packages_dir: &Path,
    record: &PackageRecord,
) -> Result<(), String> {
    let data = db
        .get_package(&record.kind, &record.name)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("it was removed")?;
    // 一覧を読んだあとに入れ直されたら、その知らせで取り込み直す
    if digest(&data) != record.sha256 {
        return Err("its content does not match its checksum".to_string());
    }
    let temp = tempfile_dir()?;
    let result = place(config, packages_dir, record, &data, &temp);
    let _ = std::fs::remove_dir_all(&temp);
    result
}

fn tempfile_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("aegis_package_sync_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 展開して、アップロードのときと同じ検査（互換性・署名の方針）を通してから置き換える
fn place(
    config: &AegisConfig,
    packages_dir: &Path,
    record: &PackageRecord,
    data: &[u8],
    temp: &Path,
) -> Result<(), String> {
    aegis_core::extract_zip_safely(data, temp, None).map_err(|e| e.to_string())?;
    let keys = |keys: &'_ [String]| (!keys.is_empty()).then(|| keys.to_vec());
    let (root, name) = if record.kind == PLUGIN {
        let root =
            crate::handlers::plugin::find_plugin_package_root(temp).map_err(|e| e.to_string())?;
        let manifest = WasmPluginLoader::validate_plugin_package(
            &root,
            keys(&config.plugins.trusted_public_keys).as_deref(),
            config.plugins.require_signatures,
        )
        .map_err(|e| e.to_string())?;
        (root, manifest.name)
    } else {
        let root =
            crate::handlers::theme::find_theme_package_root(temp).map_err(|e| e.to_string())?;
        let manifest = aegis_theme::ThemeEngine::new(packages_dir, "default")
            .validate_theme_package_with_policy(
                &root,
                keys(&config.theme.trusted_public_keys).as_deref(),
                config.theme.require_signatures,
            )
            .map_err(|e| e.to_string())?;
        (root, manifest.id)
    };
    if name != record.name {
        return Err(format!("the package is '{name}'"));
    }
    replace_package_dir(&root, &packages_dir.join(&name))?;
    mark(packages_dir, &name, &record.sha256);
    Ok(())
}

/// ほかのサーバーで入れたパッケージを取り込む。有効なテーマは読み直す
/// （読み込み済みのプラグインの更新は、1 台構成と同じく再起動か無効化・有効化で反映される）
pub async fn sync(state: &AppState) {
    if !state.bus.reaches_other_servers() {
        return;
    }
    let _guard = state.package_lock.lock().await;
    let active = state.theme.active_theme();
    let applied = apply(state.db.as_ref(), &state.config).await;
    if applied.iter().any(|p| p.kind == THEME && p.name == active) {
        if let Err(e) = state.theme.set_active_theme(&active) {
            tracing::warn!("Could not reload the updated theme '{active}': {e}");
        }
    }
}
