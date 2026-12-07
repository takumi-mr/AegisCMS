//! 有効なテーマ。`[theme].active` を、Admin Studio で切り替えた値（DB の `_aegis_settings` の
//! `theme.active`）で上書きする。切り替えたサーバーはイベントバスで知らせ、受け取ったサーバーは DB の値に揃える

use aegis_db::DatabaseAdapter;

use crate::state::AppState;

/// `_aegis_settings` の名前（値はテーマの ID）
pub const SETTING: &str = "theme.active";

/// 起動時に使うテーマ（Admin Studio で保存した値 → `[theme].active`）
pub async fn resolve(db: &dyn DatabaseAdapter, configured: &str) -> aegis_core::Result<String> {
    let settings = db.list_settings().await?;
    let Some(saved) = settings.get(SETTING) else {
        return Ok(configured.to_string());
    };
    if saved != configured {
        tracing::info!(
            "Using the theme saved from Admin Studio (overrides [theme].active): {saved}"
        );
    }
    Ok(saved.clone())
}

/// DB に保存した値に揃える。切り替えの知らせを受けたときに呼ぶ
pub async fn sync_from_db(state: &AppState) {
    let _guard = state.theme_switch_lock.lock().await;
    let saved = match state.db.list_settings().await {
        Ok(mut settings) => settings.remove(SETTING),
        Err(error) => {
            tracing::warn!("Could not read the active theme: {error}");
            return;
        }
    };
    let Some(saved) = saved else {
        return;
    };
    if saved == state.theme.active_theme() {
        return;
    }
    if let Err(error) = state.theme.set_active_theme(&saved) {
        tracing::error!(
            "Could not apply the theme switched on another server (keeping the current theme): {error}"
        );
    }
}
