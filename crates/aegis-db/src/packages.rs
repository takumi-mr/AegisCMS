//! 複数台のサーバーに配る、インストールしたプラグイン・テーマの ZIP（`_aegis_packages`）。
//! 「種類 × 名前」で 1 行で、入れ直すと上書きする

use aegis_core::{AegisError, Result};
use async_trait::async_trait;

pub const PACKAGE_TABLE: &str = "_aegis_packages";

/// 保存しているパッケージ（ZIP の中身を除く）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRecord {
    /// `plugin` / `theme`
    pub kind: String,
    pub name: String,
    /// ZIP の SHA-256（16 進）
    pub sha256: String,
}

#[async_trait]
pub trait PackageStorage: Send + Sync {
    /// 保存する（同じ種類・名前は上書き）
    async fn save_package(&self, record: &PackageRecord, data: &[u8]) -> Result<()>;

    /// 保存している一覧（種類・名前の順）
    async fn list_packages(&self) -> Result<Vec<PackageRecord>>;

    /// ZIP の中身
    async fn get_package(&self, kind: &str, name: &str) -> Result<Option<Vec<u8>>>;

    /// 消す。無ければ `false`
    async fn delete_package(&self, kind: &str, name: &str) -> Result<bool>;
}

fn db_error(e: sqlx::Error) -> AegisError {
    AegisError::Database(e.to_string())
}

/// 3 つのアダプターで同じ実装（違うのはプレースホルダと上書きの書き方だけ）
macro_rules! impl_package_storage {
    ($adapter:ty, $upsert:expr, $one:expr) => {
        #[async_trait]
        impl PackageStorage for $adapter {
            async fn save_package(&self, record: &PackageRecord, data: &[u8]) -> Result<()> {
                sqlx::query($upsert)
                    .bind(&record.kind)
                    .bind(&record.name)
                    .bind(&record.sha256)
                    .bind(data)
                    .bind(jiff::Timestamp::now().to_string())
                    .execute(&self.pool)
                    .await
                    .map_err(db_error)?;
                Ok(())
            }

            async fn list_packages(&self) -> Result<Vec<PackageRecord>> {
                let rows: Vec<(String, String, String)> = sqlx::query_as(
                    "SELECT kind, name, sha256 FROM _aegis_packages ORDER BY kind, name;",
                )
                .fetch_all(&self.pool)
                .await
                .map_err(db_error)?;
                Ok(rows
                    .into_iter()
                    .map(|(kind, name, sha256)| PackageRecord { kind, name, sha256 })
                    .collect())
            }

            async fn get_package(&self, kind: &str, name: &str) -> Result<Option<Vec<u8>>> {
                let row: Option<(Vec<u8>,)> =
                    sqlx::query_as(concat!("SELECT data FROM _aegis_packages WHERE ", $one))
                        .bind(kind)
                        .bind(name)
                        .fetch_optional(&self.pool)
                        .await
                        .map_err(db_error)?;
                Ok(row.map(|(data,)| data))
            }

            async fn delete_package(&self, kind: &str, name: &str) -> Result<bool> {
                let result = sqlx::query(concat!("DELETE FROM _aegis_packages WHERE ", $one))
                    .bind(kind)
                    .bind(name)
                    .execute(&self.pool)
                    .await
                    .map_err(db_error)?;
                Ok(result.rows_affected() > 0)
            }
        }
    };
}

impl_package_storage!(
    crate::SqliteAdapter,
    "INSERT INTO _aegis_packages (kind, name, sha256, data, updated_at) VALUES (?, ?, ?, ?, ?) \
     ON CONFLICT (kind, name) DO UPDATE SET sha256 = excluded.sha256, data = excluded.data, \
     updated_at = excluded.updated_at;",
    "kind = ? AND name = ?;"
);
impl_package_storage!(
    crate::PostgresAdapter,
    "INSERT INTO _aegis_packages (kind, name, sha256, data, updated_at) \
     VALUES ($1, $2, $3, $4, $5) ON CONFLICT (kind, name) DO UPDATE SET sha256 = excluded.sha256, \
     data = excluded.data, updated_at = excluded.updated_at;",
    "kind = $1 AND name = $2;"
);
impl_package_storage!(
    crate::MySqlAdapter,
    "INSERT INTO _aegis_packages (kind, name, sha256, data, updated_at) VALUES (?, ?, ?, ?, ?) \
     ON DUPLICATE KEY UPDATE sha256 = VALUES(sha256), data = VALUES(data), \
     updated_at = VALUES(updated_at);",
    "kind = ? AND name = ?;"
);
