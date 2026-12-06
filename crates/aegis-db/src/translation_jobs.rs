//! 自動翻訳の仕事（`_aegis_translation_jobs`）と、翻訳版ごとの翻訳の記録（`_aegis_translation_state`）
//! （docs/i18n.md の 6.3・6.5）。仕事は「原文の `id` × 翻訳先の言語」で 1 行。通知の送信待ち
//! （`notifications.rs`）と同じ作りで、再起動しても残り、複数台のサーバーでは条件付きの UPDATE
//! （`claim_translation_job`）で 1 台だけが処理する。日時は固定長の RFC 3339（UTC）の文字列で、
//! 比較は文字列で行う。3 つのダイアレクトで SQL を共有し、プレースホルダだけを呼び出し側が決める

use aegis_core::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub const TRANSLATION_JOB_TABLE: &str = "_aegis_translation_jobs";
pub const TRANSLATION_STATE_TABLE: &str = "_aegis_translation_state";

/// 処理を待っている（次の試行の日時を待つ）
pub const JOB_PENDING: &str = "pending";
/// 失敗した（再試行しない失敗・試行回数の上限）。もう一度頼むと最初からやり直す
pub const JOB_FAILED: &str = "failed";

/// INSERT / SELECT で使うカラム（順序固定）
pub const TRANSLATION_JOB_COLUMNS: [&str; 11] = [
    "id",
    "content_type",
    "content_id",
    "locale",
    "status",
    "attempts",
    "next_attempt_at",
    "locked_until",
    "last_error",
    "created_at",
    "updated_at",
];

/// 翻訳の仕事 1 つ
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TranslationJob {
    pub id: String,
    pub content_type: String,
    /// 原文の `id`
    pub content_id: String,
    /// 翻訳先の言語
    pub locale: String,
    /// `pending` / `failed`
    pub status: String,
    pub attempts: u32,
    pub next_attempt_at: String,
    /// 処理している最中のサーバーが持つ期限。過ぎていればほかのサーバーが取り直せる
    pub locked_until: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 試行の後の状態（`release_translation_job`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationJobRelease {
    pub id: String,
    pub status: String,
    pub attempts: u32,
    pub next_attempt_at: String,
    pub last_error: Option<String>,
    pub updated_at: String,
    /// 権利を取ったときの `locked_until`。今もこの値のときだけ書く
    pub lease: String,
}

#[async_trait]
pub trait TranslationJobStorage: Send + Sync {
    /// 仕事を入れる。同じ原文・言語の仕事が待っている・失敗しているなら、最初からやり直す形に
    /// 直す。処理の最中のものがあるなら何もしない（`false`）
    async fn enqueue_translation_job(&self, job: &TranslationJob) -> Result<bool>;

    /// `now` までに時刻を迎えた、誰も持っていない仕事（古い順）
    async fn due_translation_jobs(&self, now: &str, limit: u64) -> Result<Vec<TranslationJob>>;

    /// 処理の権利を `locked_until` まで取る。ほかのサーバーが持っていれば `false`
    async fn claim_translation_job(&self, id: &str, now: &str, locked_until: &str) -> Result<bool>;

    /// 終わらなかった試行の結果を残して手放す（権利が今も `lease` のときだけ）
    async fn release_translation_job(&self, release: &TranslationJobRelease) -> Result<bool>;

    /// 終わった仕事を消す（権利が今も `lease` のときだけ）
    async fn complete_translation_job(&self, id: &str, lease: &str) -> Result<bool>;

    /// 原文の仕事の一覧（言語の順）
    async fn list_translation_jobs(&self, content_id: &str) -> Result<Vec<TranslationJob>>;

    /// 原文を消したときに、その仕事を消す
    async fn delete_translation_jobs(&self, content_id: &str) -> Result<u64>;

    /// 翻訳版の翻訳の記録（JSON）。無ければ `None`
    async fn get_translation_state(&self, translation_id: &str) -> Result<Option<String>>;

    async fn put_translation_state(
        &self,
        translation_id: &str,
        segments: &str,
        now: &str,
    ) -> Result<()>;

    async fn delete_translation_state(&self, translation_id: &str) -> Result<()>;
}

pub fn build_job_insert(placeholder: impl Fn(usize) -> String) -> String {
    let placeholders: Vec<String> = (1..=TRANSLATION_JOB_COLUMNS.len())
        .map(placeholder)
        .collect();
    format!(
        "INSERT INTO {} ({}) VALUES ({});",
        TRANSLATION_JOB_TABLE,
        TRANSLATION_JOB_COLUMNS.join(", "),
        placeholders.join(", ")
    )
}

/// 持ち主のいない仕事を最初からやり直す形に直す。バインド順は next_attempt_at, updated_at, content_id, locale, now
pub fn build_job_reset(placeholder: impl Fn(usize) -> String) -> String {
    format!(
        "UPDATE {} SET status = '{}', attempts = 0, next_attempt_at = {}, last_error = NULL, \
         updated_at = {}, locked_until = NULL WHERE content_id = {} AND locale = {} \
         AND (locked_until IS NULL OR locked_until < {});",
        TRANSLATION_JOB_TABLE,
        JOB_PENDING,
        placeholder(1),
        placeholder(2),
        placeholder(3),
        placeholder(4),
        placeholder(5)
    )
}

/// 時刻を迎えた仕事。バインド順は now, now
pub fn build_due_jobs(limit: u64, placeholder: impl Fn(usize) -> String) -> String {
    format!(
        "SELECT {} FROM {} WHERE status = '{}' AND next_attempt_at <= {} \
         AND (locked_until IS NULL OR locked_until < {}) \
         ORDER BY next_attempt_at ASC, id ASC LIMIT {};",
        TRANSLATION_JOB_COLUMNS.join(", "),
        TRANSLATION_JOB_TABLE,
        JOB_PENDING,
        placeholder(1),
        placeholder(2),
        limit
    )
}

/// 権利を取る。バインド順は locked_until, id, now, now
pub fn build_job_claim(placeholder: impl Fn(usize) -> String) -> String {
    format!(
        "UPDATE {} SET locked_until = {} WHERE id = {} AND status = '{}' \
         AND (locked_until IS NULL OR locked_until < {}) AND next_attempt_at <= {};",
        TRANSLATION_JOB_TABLE,
        placeholder(1),
        placeholder(2),
        JOB_PENDING,
        placeholder(3),
        placeholder(4)
    )
}

/// 試行の結果を残して手放す。バインド順は status, attempts, next_attempt_at, last_error, updated_at, id, lease
pub fn build_job_release(placeholder: impl Fn(usize) -> String) -> String {
    format!(
        "UPDATE {} SET status = {}, attempts = {}, next_attempt_at = {}, last_error = {}, \
         updated_at = {}, locked_until = NULL WHERE id = {} AND locked_until = {};",
        TRANSLATION_JOB_TABLE,
        placeholder(1),
        placeholder(2),
        placeholder(3),
        placeholder(4),
        placeholder(5),
        placeholder(6),
        placeholder(7)
    )
}

macro_rules! translation_job_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::translation_jobs::TranslationJob {
            id: row.try_get("id").map_err(get)?,
            content_type: row.try_get("content_type").map_err(get)?,
            content_id: row.try_get("content_id").map_err(get)?,
            locale: row.try_get("locale").map_err(get)?,
            status: row.try_get("status").map_err(get)?,
            attempts: row
                .try_get::<i64, _>("attempts")
                .map_err(get)?
                .clamp(0, i64::from(u32::MAX)) as u32,
            next_attempt_at: row.try_get("next_attempt_at").map_err(get)?,
            locked_until: row.try_get("locked_until").map_err(get)?,
            last_error: row.try_get("last_error").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
        }
    }};
}
pub(crate) use translation_job_from_sqlx;

/// 各 DB アダプタに `TranslationJobStorage` を実装するマクロ
macro_rules! impl_translation_job_storage {
    ($adapter:ty, $ph:expr, $label:literal) => {
        #[async_trait::async_trait]
        impl $crate::translation_jobs::TranslationJobStorage for $adapter {
            async fn enqueue_translation_job(
                &self,
                job: &$crate::translation_jobs::TranslationJob,
            ) -> aegis_core::Result<bool> {
                let ph = $ph;
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let exists_sql = format!(
                    "SELECT id FROM {} WHERE content_id = {} AND locale = {};",
                    $crate::translation_jobs::TRANSLATION_JOB_TABLE,
                    ph(1),
                    ph(2)
                );
                let mut tx = self.pool.begin().await.map_err(db_err)?;
                let reset = sqlx::query(&$crate::translation_jobs::build_job_reset($ph))
                    .bind(&job.next_attempt_at)
                    .bind(&job.updated_at)
                    .bind(&job.content_id)
                    .bind(&job.locale)
                    .bind(&job.created_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                // 更新した行の数は、値が変わらないと 0 になる DB がある。あるかどうかは別に確かめる
                let exists = sqlx::query(&exists_sql)
                    .bind(&job.content_id)
                    .bind(&job.locale)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_err)?
                    .is_some();
                if exists {
                    tx.commit().await.map_err(db_err)?;
                    return Ok(reset.rows_affected() > 0);
                }
                let inserted = sqlx::query(&$crate::translation_jobs::build_job_insert($ph))
                    .bind(&job.id)
                    .bind(&job.content_type)
                    .bind(&job.content_id)
                    .bind(&job.locale)
                    .bind(&job.status)
                    .bind(i64::from(job.attempts))
                    .bind(&job.next_attempt_at)
                    .bind(&job.locked_until)
                    .bind(&job.last_error)
                    .bind(&job.created_at)
                    .bind(&job.updated_at)
                    .execute(&mut *tx)
                    .await;
                match inserted {
                    Ok(_) => {
                        tx.commit().await.map_err(db_err)?;
                        Ok(true)
                    }
                    // 同時に入れた別のサーバーが先に入れた（一意制約）: 仕事は 1 つ入っている
                    Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Ok(false),
                    Err(e) => Err(db_err(e)),
                }
            }

            async fn due_translation_jobs(
                &self,
                now: &str,
                limit: u64,
            ) -> aegis_core::Result<Vec<$crate::translation_jobs::TranslationJob>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let rows = sqlx::query(&$crate::translation_jobs::build_due_jobs(limit, $ph))
                    .bind(now)
                    .bind(now)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(db_err)?;
                let mut jobs = Vec::with_capacity(rows.len());
                for r in &rows {
                    jobs.push($crate::translation_jobs::translation_job_from_sqlx!(r));
                }
                Ok(jobs)
            }

            async fn claim_translation_job(
                &self,
                id: &str,
                now: &str,
                locked_until: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let res = sqlx::query(&$crate::translation_jobs::build_job_claim($ph))
                    .bind(locked_until)
                    .bind(id)
                    .bind(now)
                    .bind(now)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn release_translation_job(
                &self,
                r: &$crate::translation_jobs::TranslationJobRelease,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let res = sqlx::query(&$crate::translation_jobs::build_job_release($ph))
                    .bind(&r.status)
                    .bind(i64::from(r.attempts))
                    .bind(&r.next_attempt_at)
                    .bind(&r.last_error)
                    .bind(&r.updated_at)
                    .bind(&r.id)
                    .bind(&r.lease)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn complete_translation_job(
                &self,
                id: &str,
                lease: &str,
            ) -> aegis_core::Result<bool> {
                let ph = $ph;
                let sql = format!(
                    "DELETE FROM {} WHERE id = {} AND locked_until = {};",
                    $crate::translation_jobs::TRANSLATION_JOB_TABLE,
                    ph(1),
                    ph(2)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let res = sqlx::query(&sql)
                    .bind(id)
                    .bind(lease)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn list_translation_jobs(
                &self,
                content_id: &str,
            ) -> aegis_core::Result<Vec<$crate::translation_jobs::TranslationJob>> {
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE content_id = {} ORDER BY locale ASC;",
                    $crate::translation_jobs::TRANSLATION_JOB_COLUMNS.join(", "),
                    $crate::translation_jobs::TRANSLATION_JOB_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let rows = sqlx::query(&sql)
                    .bind(content_id)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(db_err)?;
                let mut jobs = Vec::with_capacity(rows.len());
                for r in &rows {
                    jobs.push($crate::translation_jobs::translation_job_from_sqlx!(r));
                }
                Ok(jobs)
            }

            async fn delete_translation_jobs(&self, content_id: &str) -> aegis_core::Result<u64> {
                let ph = $ph;
                let sql = format!(
                    "DELETE FROM {} WHERE content_id = {};",
                    $crate::translation_jobs::TRANSLATION_JOB_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let res = sqlx::query(&sql)
                    .bind(content_id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected())
            }

            async fn get_translation_state(
                &self,
                translation_id: &str,
            ) -> aegis_core::Result<Option<String>> {
                let ph = $ph;
                let sql = format!(
                    "SELECT segments FROM {} WHERE translation_id = {};",
                    $crate::translation_jobs::TRANSLATION_STATE_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let row = sqlx::query(&sql)
                    .bind(translation_id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some(r.try_get("segments").map_err(db_err)?)),
                    None => Ok(None),
                }
            }

            async fn put_translation_state(
                &self,
                translation_id: &str,
                segments: &str,
                now: &str,
            ) -> aegis_core::Result<()> {
                let ph = $ph;
                let delete = format!(
                    "DELETE FROM {} WHERE translation_id = {};",
                    $crate::translation_jobs::TRANSLATION_STATE_TABLE,
                    ph(1)
                );
                let insert = format!(
                    "INSERT INTO {} (translation_id, segments, updated_at) VALUES ({}, {}, {});",
                    $crate::translation_jobs::TRANSLATION_STATE_TABLE,
                    ph(1),
                    ph(2),
                    ph(3)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let mut tx = self.pool.begin().await.map_err(db_err)?;
                sqlx::query(&delete)
                    .bind(translation_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                sqlx::query(&insert)
                    .bind(translation_id)
                    .bind(segments)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                tx.commit().await.map_err(db_err)?;
                Ok(())
            }

            async fn delete_translation_state(
                &self,
                translation_id: &str,
            ) -> aegis_core::Result<()> {
                let ph = $ph;
                let sql = format!(
                    "DELETE FROM {} WHERE translation_id = {};",
                    $crate::translation_jobs::TRANSLATION_STATE_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                sqlx::query(&sql)
                    .bind(translation_id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }
        }
    };
}
pub(crate) use impl_translation_job_storage;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_translation_job_sql() {
        assert_eq!(
            build_job_claim(|_| "?".to_string()),
            "UPDATE _aegis_translation_jobs SET locked_until = ? WHERE id = ? \
             AND status = 'pending' AND (locked_until IS NULL OR locked_until < ?) \
             AND next_attempt_at <= ?;"
        );
        assert!(build_due_jobs(5, |i| format!("${}", i))
            .contains("next_attempt_at <= $1 AND (locked_until IS NULL OR locked_until < $2)"));
    }
}
