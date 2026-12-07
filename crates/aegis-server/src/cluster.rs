//! 複数台のサーバーで動かすときの連携。
//! - Admin Studio での変更（プラグインの有効・無効・実行順・設定値、通知のテンプレート）をイベントバス（`aegis_cache::EventBus`、
//!   `[cache]` と同じバックエンド）で知らせ、受け取ったサーバーが DB・キャッシュから読み直す。知らせは送った
//!   サーバー自身にも届くので、1 台（メモリ）でも複数台（Redis）でも同じ処理になる
//! - `[cache].backend = "memory"` はセッションも知らせもプロセスの中だけなので 1 台でしか使えない。
//!   [`SingleServerGuard`] が DB に生存の印を書き、同じ DB で 2 台目が動いていれば起動を断る

use std::sync::{Arc, RwLock};
use std::time::Duration;

use aegis_cache::{BusMessage, BusSubscription, CacheBackendKind};
use aegis_db::DatabaseAdapter;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::adjacent::AdjacentOverrides;
use crate::headers::HeaderOverrides;
use crate::seo::SeoOverrides;
use crate::site::SiteOverrides;
use crate::state::AppState;

/// 有効なプラグインの一覧（実行順）が変わった。受け取ったら DB の一覧に揃える
pub const TOPIC_PLUGINS: &str = "plugins.enabled";
/// プラグインの設定値が変わった（payload はプラグイン名）。受け取ったらキャッシュから読み直す
pub const TOPIC_PLUGIN_SETTINGS: &str = "plugins.settings";
/// 通知のテンプレートが Admin Studio で編集された。受け取ったら DB から読み直す
pub const TOPIC_NOTIFICATION_TEMPLATES: &str = "notifications.templates";
/// リダイレクトの規則が変わった。受け取ったら DB から読み直す
pub const TOPIC_REDIRECTS: &str = "redirects";
/// お知らせバナーが変わった。受け取ったら DB から読み直す
pub const TOPIC_NOTICES: &str = "notices";
pub const TOPIC_SYSTEM_SETTINGS: &str = "system.settings";
/// 有効なテーマが切り替わった。受け取ったら DB の値に揃える
pub const TOPIC_THEME: &str = "theme.active";
/// プラグイン・テーマがインストールされた。受け取ったら DB から取り込む
pub const TOPIC_PACKAGES: &str = "packages";
/// サイト名・favicon・前後の記事・SEO・共通ヘッダーが変わった。受け取ったら DB から読み直す
pub const TOPIC_SITE_SETTINGS: &str = "site.settings";

const SYSTEM_SETTINGS_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// ほかのサーバー（と自分）に知らせる。届かなくても操作は失敗にしない（ほかのサーバーは再接続・再起動で揃う）
pub async fn announce(state: &AppState, topic: &str, payload: &str) {
    if let Err(e) = state.bus.publish(topic, payload).await {
        tracing::warn!(
            "Could not tell the other servers about '{}' (they catch up when they reconnect or restart): {}",
            topic,
            e
        );
    }
}

/// 知らせを受け取って反映し続ける。`subscription` は起動の早いうちに作っておく（読み込みとの間の取りこぼしを防ぐ）
pub fn spawn_listener(state: Arc<AppState>, mut subscription: BusSubscription) {
    tokio::spawn(async move {
        let receive_events = async {
            while let Some(message) = subscription.recv().await {
                handle(&state, message).await;
            }
        };
        if state.config.cache.backend != CacheBackendKind::Redis {
            receive_events.await;
            return;
        }
        let reconcile_settings = async {
            let mut ticks = tokio::time::interval_at(
                tokio::time::Instant::now() + SYSTEM_SETTINGS_REFRESH_INTERVAL,
                SYSTEM_SETTINGS_REFRESH_INTERVAL,
            );
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticks.tick().await;
                crate::system::refresh(&state).await;
            }
        };
        tokio::select! {
            () = receive_events => {}
            _ = reconcile_settings => {}
        }
    });
}

pub async fn handle(state: &AppState, message: BusMessage) {
    match message {
        BusMessage::Event { topic, payload } => match topic.as_str() {
            TOPIC_PLUGINS => sync_plugins(state).await,
            TOPIC_SYSTEM_SETTINGS => crate::system::refresh(state).await,
            TOPIC_PLUGIN_SETTINGS => {
                if aegis_core::is_valid_plugin_name(&payload) {
                    crate::handlers::plugin::refresh_plugin_settings(state, &payload).await;
                }
            }
            TOPIC_NOTICES => reload_notices(state).await,
            TOPIC_THEME => crate::active_theme::sync_from_db(state).await,
            TOPIC_PACKAGES => crate::package_sync::sync(state).await,
            TOPIC_SITE_SETTINGS => reload_site_settings(state).await,
            crate::queries::TOPIC_QUERIES => crate::queries::handle_event(state, &payload).await,
            TOPIC_REDIRECTS => reload_redirects(state).await,
            TOPIC_NOTIFICATION_TEMPLATES => {
                crate::handlers::notifications::reload_templates(state).await
            }
            #[cfg(feature = "search")]
            crate::search::TOPIC_SEARCH => crate::search::handle_event(state, &payload).await,
            _ => tracing::debug!("Ignoring event bus topic '{}'", topic),
        },
        BusMessage::Resync => {
            crate::system::refresh(state).await;
            reload_site_settings(state).await;
            reload_notices(state).await;
            reload_redirects(state).await;
            state.queries.refresh(state, None).await;
            crate::package_sync::sync(state).await;
            sync_plugins(state).await;
            crate::active_theme::sync_from_db(state).await;
            crate::handlers::notifications::reload_templates(state).await;
            let mut names: Vec<String> = state
                .plugin_settings
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .keys()
                .cloned()
                .collect();
            for name in state.plugin_registry.enabled().await {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            for name in names {
                crate::handlers::plugin::refresh_plugin_settings(state, &name).await;
            }
            // 切断中に届かなかったコンテンツの変更を取り込む
            #[cfg(feature = "search")]
            crate::search::rebuild(state).await;
        }
    }
}

/// DB を読めなければ、今の値を使い続ける
async fn reload_site_settings(state: &AppState) {
    let settings = match state.db.list_settings().await {
        Ok(settings) => settings,
        Err(error) => {
            tracing::warn!("Could not reload the site settings: {error}");
            return;
        }
    };
    replace(&state.site, SiteOverrides::from_settings(&settings));
    replace(&state.adjacent, AdjacentOverrides::from_settings(&settings));
    replace(&state.seo, SeoOverrides::from_settings(&settings));
    replace(&state.headers, HeaderOverrides::from_settings(&settings));
}

fn replace<T>(current: &RwLock<T>, next: T) {
    *current
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = next;
}

async fn reload_notices(state: &AppState) {
    let mut current = state.notices.write().await;
    match crate::notices::NoticeList::try_load(state.db.as_ref()).await {
        Ok(saved) => *current = saved,
        Err(error) => tracing::warn!("Could not reload notices: {error}"),
    }
}

async fn reload_redirects(state: &AppState) {
    let mut current = state.redirects.write().await;
    match crate::redirects::RedirectTable::try_load(state.db.as_ref()).await {
        Ok(saved) => *current = saved,
        Err(error) => tracing::warn!("Could not reload redirects: {error}"),
    }
}

async fn sync_plugins(state: &AppState) {
    if let Err(e) = crate::plugin_registry::sync_from_db(state).await {
        tracing::error!(
            "Could not apply the plugin list switched on another server (keeping the current plugins): {}",
            e
        );
    }
}

/// `_aegis_settings` の名前（値は [`Heartbeat`] の JSON）
pub const INSTANCE_SETTING: &str = "server.memory_cache_instance";

/// 生存の印を書き直す間隔
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Heartbeat {
    /// 起動ごとの ID
    id: String,
    /// 書き直すたびに増やす（時計がずれていても、動いているかを値の変化で確かめられる）
    beat: u64,
    at: Timestamp,
}

/// `[cache].backend = "memory"` のサーバーが同じ DB で 1 台だけ動くようにする
pub struct SingleServerGuard {
    db: Arc<dyn DatabaseAdapter>,
    id: String,
    task: tokio::task::JoinHandle<()>,
}

impl SingleServerGuard {
    /// 同じ DB で別のサーバー（メモリキャッシュ）が動いていればエラー。前の印が新しければ、書き直されるかを
    /// `interval` の 2 倍だけ待って確かめる（異常終了した直後の再起動は少し待つだけで起動する）
    pub async fn acquire(db: Arc<dyn DatabaseAdapter>, interval: Duration) -> anyhow::Result<Self> {
        let id = uuid::Uuid::new_v4().to_string();
        if let Some(other) = read(db.as_ref()).await? {
            let age = Duration::try_from(Timestamp::now() - other.at).unwrap_or_default();
            if age < interval * 3 {
                tracing::info!(
                    "Another server with [cache].backend = \"memory\" was running on this database {:?} ago; checking whether it still is",
                    age
                );
                tokio::time::sleep(interval * 2).await;
                if read(db.as_ref()).await?.is_some_and(|again| again != other) {
                    anyhow::bail!(
                        "Another AegisCMS server with [cache].backend = \"memory\" is running on this database. \
                         The in-memory cache (login sessions, plugin switches) is not shared between servers: \
                         set [cache].backend = \"redis\" to run several servers"
                    );
                }
            }
        }

        let mut heartbeat = Heartbeat {
            id: id.clone(),
            beat: 0,
            at: Timestamp::now(),
        };
        write(db.as_ref(), &heartbeat).await?;
        let task_db = db.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                match read(task_db.as_ref()).await {
                    Ok(Some(other)) if other.id != heartbeat.id => tracing::error!(
                        "Another AegisCMS server with [cache].backend = \"memory\" is running on this database: \
                         sessions and plugin switches are not shared. Use [cache].backend = \"redis\" for several servers"
                    ),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("Could not read {}: {}", INSTANCE_SETTING, e),
                }
                heartbeat.beat += 1;
                heartbeat.at = Timestamp::now();
                if let Err(e) = write(task_db.as_ref(), &heartbeat).await {
                    tracing::warn!("Could not write {}: {}", INSTANCE_SETTING, e);
                }
            }
        });
        Ok(Self { db, id, task })
    }

    /// 終了時: 印を消す（すぐに再起動しても待たない）
    pub async fn release(self) {
        self.task.abort();
        if let Ok(Some(current)) = read(self.db.as_ref()).await {
            if current.id == self.id {
                if let Err(e) = self.db.delete_setting(INSTANCE_SETTING).await {
                    tracing::warn!("Could not remove {}: {}", INSTANCE_SETTING, e);
                }
            }
        }
    }
}

async fn read(db: &dyn DatabaseAdapter) -> aegis_core::Result<Option<Heartbeat>> {
    let settings = db.list_settings().await?;
    // 読めない値は無いものとして上書きする
    Ok(settings
        .get(INSTANCE_SETTING)
        .and_then(|value| serde_json::from_str(value).ok()))
}

async fn write(db: &dyn DatabaseAdapter, heartbeat: &Heartbeat) -> aegis_core::Result<()> {
    let value = serde_json::to_string(heartbeat).unwrap_or_default();
    db.set_setting(INSTANCE_SETTING, &value).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_runtime::PluginSupervisor;

    const INTERVAL: Duration = Duration::from_millis(100);

    #[tokio::test]
    async fn resync_reloads_notices_and_redirects_from_the_database() {
        let state = crate::test_support::test_state(PluginSupervisor::new()).await;
        let now = Timestamp::now().to_string();
        let mut notices = crate::notices::NoticeList::default();
        let input = serde_json::from_value(serde_json::json!({"message": "New notice"})).unwrap();
        notices.add(&input, "notice".to_string(), &now).unwrap();
        notices.save(state.db.as_ref()).await.unwrap();
        let mut redirects = crate::redirects::RedirectTable::default();
        let input =
            serde_json::from_value(serde_json::json!({"from": "/old", "to": "/new"})).unwrap();
        redirects
            .add(&input, &[], "redirect".to_string(), &now)
            .unwrap();
        redirects.save(state.db.as_ref()).await.unwrap();

        handle(&state, BusMessage::Resync).await;

        assert_eq!(state.notices.read().await.items()[0].message, "New notice");
        assert_eq!(state.redirects.read().await.rules()[0].to, "/new");
    }

    #[tokio::test]
    async fn site_settings_changed_on_another_server_are_reloaded() {
        let state = crate::test_support::test_state(PluginSupervisor::new()).await;
        for (name, value) in [
            (crate::site::TITLE_SETTING, "New title"),
            (crate::adjacent::SAME_CATEGORY_SETTING, "true"),
            (crate::seo::META_DESCRIPTION_SETTING, "New description"),
            (crate::headers::CSP_SETTING, "default-src 'self'"),
        ] {
            state.db.set_setting(name, value).await.unwrap();
        }

        handle(
            &state,
            BusMessage::Event {
                topic: TOPIC_SITE_SETTINGS.to_string(),
                payload: String::new(),
            },
        )
        .await;

        assert_eq!(
            state.site.read().unwrap().title.as_deref(),
            Some("New title")
        );
        assert_eq!(state.adjacent.read().unwrap().same_category, Some(true));
        assert_eq!(
            state.seo.read().unwrap().meta_description.as_deref(),
            Some("New description")
        );
        assert_eq!(
            state
                .headers
                .read()
                .unwrap()
                .content_security_policy
                .as_deref(),
            Some("default-src 'self'")
        );
    }

    #[tokio::test]
    async fn resync_loads_system_settings_from_the_database() {
        let state = crate::test_support::test_state(PluginSupervisor::new()).await;
        assert!(!state.system().maintenance_mode);
        state
            .db
            .set_setting(crate::system::MAINTENANCE_MODE_SETTING, "true")
            .await
            .unwrap();

        handle(&state, BusMessage::Resync).await;

        assert!(state.system().maintenance_mode);
    }

    #[tokio::test]
    async fn test_second_memory_cache_server_is_refused() {
        let state = crate::test_support::test_state(PluginSupervisor::new()).await;
        let first = SingleServerGuard::acquire(state.db.clone(), INTERVAL)
            .await
            .unwrap();

        let err = SingleServerGuard::acquire(state.db.clone(), INTERVAL)
            .await
            .err()
            .expect("the first server is still running");
        assert!(err.to_string().contains("redis"), "{}", err);

        // After a clean shutdown the next server starts at once
        first.release().await;
        let started = std::time::Instant::now();
        let second = SingleServerGuard::acquire(state.db.clone(), INTERVAL)
            .await
            .unwrap();
        assert!(started.elapsed() < INTERVAL);
        second.release().await;
        assert!(!state
            .db
            .list_settings()
            .await
            .unwrap()
            .contains_key(INSTANCE_SETTING));
    }

    #[tokio::test]
    async fn test_server_restarting_after_a_crash_takes_over() {
        let state = crate::test_support::test_state(PluginSupervisor::new()).await;
        // A fresh mark that is no longer rewritten (the server was killed)
        let crashed = SingleServerGuard::acquire(state.db.clone(), INTERVAL)
            .await
            .unwrap();
        crashed.task.abort();

        let next = SingleServerGuard::acquire(state.db.clone(), INTERVAL)
            .await
            .unwrap();
        let saved = read(state.db.as_ref()).await.unwrap().unwrap();
        assert_eq!(saved.id, next.id);
        next.release().await;
    }
}
