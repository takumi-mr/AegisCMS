//! 監査ログの出力先の組み立てと、保持期間による削除

use std::sync::Arc;

use aegis_audit::{AuditConfig, AuditService, AuditSinkKind};
use aegis_core::time::{days, Timestamp};
use aegis_core::{AuditAction, AuditEvent, AuditOutcome};
use aegis_db::{DatabaseAdapter, DatabaseConfig};

async fn database() -> Arc<dyn DatabaseAdapter> {
    let db = aegis_db::create_database_adapter(&DatabaseConfig {
        url: "sqlite::memory:".to_string(),
        ..DatabaseConfig::default()
    })
    .await
    .unwrap();
    db.init().await.unwrap();
    db
}

fn event() -> AuditEvent {
    AuditEvent::new(AuditAction::AuditPurge, AuditOutcome::Success)
}

#[tokio::test]
async fn events_older_than_the_retention_period_are_purged() {
    let config = AuditConfig {
        enabled: true,
        sinks: vec![
            AuditSinkKind::Database,
            AuditSinkKind::Database,
            AuditSinkKind::Log,
            AuditSinkKind::Prometheus,
        ],
        retention_days: 30,
        ..AuditConfig::default()
    };
    let service = AuditService::from_config(&config, database().await);
    assert!(service.is_enabled());
    assert!(service.reader().is_some());
    assert!(service.metrics().is_some());
    assert_eq!(service.retention_days(), Some(30));

    service.record(event()).await;
    assert_eq!(service.purge_expired(Timestamp::now()).await.unwrap(), 0);
    // 31 日後には削除の対象になる
    assert_eq!(
        service
            .purge_expired(Timestamp::now() + days(31))
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn nothing_is_purged_without_a_database_sink_or_when_disabled() {
    for config in [
        AuditConfig {
            enabled: true,
            sinks: vec![AuditSinkKind::Log],
            retention_days: 30,
            ..AuditConfig::default()
        },
        AuditConfig {
            enabled: false,
            retention_days: 30,
            ..AuditConfig::default()
        },
    ] {
        let service = Arc::new(AuditService::from_config(&config, database().await));
        assert_eq!(service.retention_days(), None);
        service.spawn_retention_task();
        service.record(event()).await;
        assert_eq!(
            service
                .purge_expired(Timestamp::now() + days(31))
                .await
                .unwrap(),
            0
        );
    }
}
