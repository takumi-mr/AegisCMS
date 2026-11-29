//! 掲示板テーブル（`_aegis_forum_categories`, `_aegis_forum_threads`, `_aegis_forum_posts`, `_aegis_forum_reports`）とストレージ。
//! SQLite / PostgreSQL / MySQL の 3 つのダイアレクトで SQL を共有し、
//! キーセット（カーソル）ページネーションで高速にスレッド・投稿を取得する。

use aegis_core::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// カテゴリのテーブル名
pub const FORUM_CATEGORY_TABLE: &str = "_aegis_forum_categories";
/// スレッドのテーブル名
pub const FORUM_THREAD_TABLE: &str = "_aegis_forum_threads";
/// 投稿（レス）のテーブル名
pub const FORUM_POST_TABLE: &str = "_aegis_forum_posts";
/// 通報のテーブル名
pub const FORUM_REPORT_TABLE: &str = "_aegis_forum_reports";

pub const CATEGORY_COLUMNS: [&str; 8] = [
    "id",
    "slug",
    "name",
    "description",
    "position",
    "visibility",
    "created_at",
    "updated_at",
];

pub const THREAD_COLUMNS: [&str; 13] = [
    "id",
    "category_id",
    "title",
    "author_id",
    "author_kind",
    "author_name",
    "status",
    "is_pinned",
    "is_locked",
    "post_count",
    "last_post_at",
    "created_at",
    "updated_at",
];

pub const POST_COLUMNS: [&str; 15] = [
    "id",
    "thread_id",
    "post_number",
    "author_id",
    "author_kind",
    "author_name",
    "body",
    "status",
    "reply_to_post_id",
    "reply_to_number",
    "is_deleted",
    "ip",
    "user_agent",
    "created_at",
    "updated_at",
];

pub const REPORT_COLUMNS: [&str; 11] = [
    "id",
    "target_type",
    "target_id",
    "thread_id",
    "reason",
    "reporter_id",
    "reporter_ip",
    "status",
    "resolved_by",
    "created_at",
    "updated_at",
];

fn default_visibility() -> String {
    "public".to_string()
}

fn default_approved_status() -> String {
    "approved".to_string()
}

/// カテゴリ（板）のレコード
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForumCategoryRecord {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub position: i64,
    /// 誰が読み書きできるか: `public`（だれでも）/ `members`（会員とスタッフ）/ `staff`（スタッフだけ）
    #[serde(default = "default_visibility")]
    pub visibility: String,
    pub created_at: String,
    pub updated_at: String,
}

/// スレッドのレコード
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForumThreadRecord {
    pub id: String,
    pub category_id: String,
    pub title: String,
    pub author_id: Option<String>,
    /// 投稿者の種類: `staff`（CMS のアカウント）/ `member`（会員）。匿名は `None`
    #[serde(default)]
    pub author_kind: Option<String>,
    pub author_name: String,
    #[serde(default = "default_approved_status")]
    pub status: String,
    pub is_pinned: bool,
    pub is_locked: bool,
    pub post_count: u64,
    pub last_post_at: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 投稿（レス）のレコード
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForumPostRecord {
    pub id: String,
    pub thread_id: String,
    pub post_number: u64,
    pub author_id: Option<String>,
    /// 投稿者の種類: `staff` / `member`。匿名は `None`
    #[serde(default)]
    pub author_kind: Option<String>,
    pub author_name: String,
    pub body: String,
    #[serde(default = "default_approved_status")]
    pub status: String,
    pub reply_to_post_id: Option<String>,
    pub reply_to_number: Option<u64>,
    pub is_deleted: bool,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 通報のレコード
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForumReportRecord {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub thread_id: String,
    pub reason: String,
    pub reporter_id: Option<String>,
    pub reporter_ip: Option<String>,
    pub status: String,
    pub resolved_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// スレッド一覧取得条件（キーセットページネーション対応）
#[derive(Debug, Clone, Default)]
pub struct ThreadListQuery {
    pub category_id: Option<String>,
    /// `approved` / `pending` / `spam` / `trash`（`None` はすべての状態）
    pub status: Option<String>,
    /// キーセット: カーソル (last_post_at, id)
    pub before_last_post_at: Option<String>,
    pub before_id: Option<String>,
    pub limit: u64,
    /// 先頭から読み飛ばす件数（ページ番号ベースのページ分割用。0 なら読み飛ばさない）
    pub offset: u64,
}

/// 返信として足すときの条件（[`ForumStorage::insert_post`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplyGuard {
    /// このレス数に達したらスレッドをロックする（0 ならロックしない）
    pub auto_lock_post_count: u64,
}

/// 投稿一覧取得条件（キーセットページネーション対応）
#[derive(Debug, Clone, Default)]
pub struct PostListQuery {
    pub thread_id: String,
    /// `approved` / `pending` / `spam` / `trash`（`None` はすべての状態）
    pub status: Option<String>,
    /// キーセット: 指定した post_number より後のレスを取得（0なら最初から）
    pub after_post_number: u64,
    pub limit: u64,
    /// 先頭から読み飛ばす件数（ページ番号ベースのページ分割用。0 なら読み飛ばさない）
    pub offset: u64,
}

#[async_trait]
pub trait ForumStorage: Send + Sync {
    // カテゴリ操作
    async fn insert_category(&self, cat: &ForumCategoryRecord) -> Result<()>;
    async fn get_category(&self, id: &str) -> Result<Option<ForumCategoryRecord>>;
    async fn get_category_by_slug(&self, slug: &str) -> Result<Option<ForumCategoryRecord>>;
    async fn list_categories(&self) -> Result<Vec<ForumCategoryRecord>>;
    async fn update_category(&self, cat: &ForumCategoryRecord) -> Result<bool>;
    async fn delete_category(&self, id: &str) -> Result<bool>;

    // スレッド操作
    async fn insert_thread(
        &self,
        thread: &ForumThreadRecord,
        first_post: &ForumPostRecord,
    ) -> Result<()>;
    async fn get_thread(&self, id: &str) -> Result<Option<ForumThreadRecord>>;
    async fn list_threads(&self, query: &ThreadListQuery) -> Result<Vec<ForumThreadRecord>>;
    /// 条件に合うスレッドの総数（`limit` `offset` とカーソルは見ない。ページ数の計算用）
    async fn count_threads(&self, query: &ThreadListQuery) -> Result<u64>;
    async fn set_thread_pinned(&self, id: &str, pinned: bool, updated_at: &str) -> Result<bool>;
    async fn set_thread_locked(&self, id: &str, locked: bool, updated_at: &str) -> Result<bool>;
    async fn set_thread_status(&self, id: &str, status: &str, updated_at: &str) -> Result<bool>;
    async fn delete_thread(&self, id: &str) -> Result<bool>;

    // 投稿操作
    /// レスを足して、レス番号を返す。`reply` を渡すと、返信として足す: ロックされたスレッドには足さず
    /// （`PermissionDenied`）、足したレスで `auto_lock_post_count` に達したら同じ文でロックする（同時の返信で
    /// ロックや上限をすり抜けない）。復元（バックアップ）は `None` で、ロック済みのスレッドにも戻す
    async fn insert_post(
        &self,
        post: &mut ForumPostRecord,
        reply: Option<ReplyGuard>,
    ) -> Result<u64>;
    async fn get_post(&self, id: &str) -> Result<Option<ForumPostRecord>>;
    async fn list_posts(&self, query: &PostListQuery) -> Result<Vec<ForumPostRecord>>;
    /// 条件に合うレスの総数（`limit` `offset` と `after_post_number` は見ない。ページ数の計算用）
    async fn count_posts(&self, query: &PostListQuery) -> Result<u64>;
    async fn set_post_status(&self, id: &str, status: &str, updated_at: &str) -> Result<bool>;
    async fn delete_post(&self, id: &str, updated_at: &str) -> Result<bool>;
    async fn has_approved_forum_post(
        &self,
        author_name: &str,
        author: Option<(&str, &str)>,
    ) -> Result<bool>;
    /// 会員が退会するとき、その会員のスレッドとレスを匿名にする（投稿は残す）。
    /// 会員との紐づき・投稿者名・IP・User-Agent を消す。匿名にした件数（スレッド + レス）を返す
    async fn anonymize_member_forum_posts(&self, member_id: &str) -> Result<u64>;
    /// 会員のスレッド数とレス数（スレッドの1つ目の投稿を含む）。管理画面の会員の詳細に出す
    async fn count_member_forum_posts(&self, member_id: &str) -> Result<(u64, u64)>;

    // 通報操作
    async fn insert_report(&self, report: &ForumReportRecord) -> Result<()>;
    async fn get_report(&self, id: &str) -> Result<Option<ForumReportRecord>>;
    async fn list_reports(
        &self,
        status: Option<&str>,
        limit: u64,
    ) -> Result<Vec<ForumReportRecord>>;
    async fn set_report_status(
        &self,
        id: &str,
        status: &str,
        resolved_by: Option<&str>,
        updated_at: &str,
    ) -> Result<bool>;
}

macro_rules! forum_cat_row_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::forum::ForumCategoryRecord {
            id: row.try_get("id").map_err(get)?,
            slug: row.try_get("slug").map_err(get)?,
            name: row.try_get("name").map_err(get)?,
            description: row.try_get("description").map_err(get)?,
            position: row.try_get::<i64, _>("position").map_err(get)?,
            visibility: row.try_get("visibility").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
        }
    }};
}

macro_rules! forum_th_row_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::forum::ForumThreadRecord {
            id: row.try_get("id").map_err(get)?,
            category_id: row.try_get("category_id").map_err(get)?,
            title: row.try_get("title").map_err(get)?,
            author_id: row.try_get("author_id").map_err(get)?,
            author_kind: row.try_get("author_kind").map_err(get)?,
            author_name: row.try_get("author_name").map_err(get)?,
            status: row.try_get("status").map_err(get)?,
            is_pinned: row.try_get::<i64, _>("is_pinned").map_err(get)? != 0,
            is_locked: row.try_get::<i64, _>("is_locked").map_err(get)? != 0,
            post_count: row.try_get::<i64, _>("post_count").map_err(get)? as u64,
            last_post_at: row.try_get("last_post_at").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
        }
    }};
}

macro_rules! forum_post_row_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::forum::ForumPostRecord {
            id: row.try_get("id").map_err(get)?,
            thread_id: row.try_get("thread_id").map_err(get)?,
            post_number: row.try_get::<i64, _>("post_number").map_err(get)? as u64,
            author_id: row.try_get("author_id").map_err(get)?,
            author_kind: row.try_get("author_kind").map_err(get)?,
            author_name: row.try_get("author_name").map_err(get)?,
            body: row.try_get("body").map_err(get)?,
            status: row.try_get("status").map_err(get)?,
            reply_to_post_id: row.try_get("reply_to_post_id").map_err(get)?,
            reply_to_number: row
                .try_get::<Option<i64>, _>("reply_to_number")
                .map_err(get)?
                .map(|n| n as u64),
            is_deleted: row.try_get::<i64, _>("is_deleted").map_err(get)? != 0,
            ip: row.try_get("ip").map_err(get)?,
            user_agent: row.try_get("user_agent").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
        }
    }};
}

macro_rules! forum_rep_row_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::forum::ForumReportRecord {
            id: row.try_get("id").map_err(get)?,
            target_type: row.try_get("target_type").map_err(get)?,
            target_id: row.try_get("target_id").map_err(get)?,
            thread_id: row.try_get("thread_id").map_err(get)?,
            reason: row.try_get("reason").map_err(get)?,
            reporter_id: row.try_get("reporter_id").map_err(get)?,
            reporter_ip: row.try_get("reporter_ip").map_err(get)?,
            status: row.try_get("status").map_err(get)?,
            resolved_by: row.try_get("resolved_by").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
        }
    }};
}

pub(crate) use forum_cat_row_from_sqlx;
pub(crate) use forum_post_row_from_sqlx;
pub(crate) use forum_rep_row_from_sqlx;
pub(crate) use forum_th_row_from_sqlx;

macro_rules! impl_forum_storage {
    ($adapter:ty, $ph:expr, $label:literal) => {
        #[async_trait::async_trait]
        impl $crate::forum::ForumStorage for $adapter {
            async fn insert_category(
                &self,
                cat: &$crate::forum::ForumCategoryRecord,
            ) -> aegis_core::Result<()> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let placeholders: Vec<String> = (1..=8).map(ph).collect();
                let sql = format!(
                    "INSERT INTO {} ({}) VALUES ({});",
                    $crate::forum::FORUM_CATEGORY_TABLE,
                    $crate::forum::CATEGORY_COLUMNS.join(", "),
                    placeholders.join(", ")
                );
                sqlx::query(&sql)
                    .bind(&cat.id)
                    .bind(&cat.slug)
                    .bind(&cat.name)
                    .bind(&cat.description)
                    .bind(cat.position)
                    .bind(&cat.visibility)
                    .bind(&cat.created_at)
                    .bind(&cat.updated_at)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }

            async fn get_category(
                &self,
                id: &str,
            ) -> aegis_core::Result<Option<$crate::forum::ForumCategoryRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE id = {};",
                    $crate::forum::CATEGORY_COLUMNS.join(", "),
                    $crate::forum::FORUM_CATEGORY_TABLE,
                    ph(1)
                );
                let row = sqlx::query(&sql)
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::forum::forum_cat_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn get_category_by_slug(
                &self,
                slug: &str,
            ) -> aegis_core::Result<Option<$crate::forum::ForumCategoryRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE slug = {};",
                    $crate::forum::CATEGORY_COLUMNS.join(", "),
                    $crate::forum::FORUM_CATEGORY_TABLE,
                    ph(1)
                );
                let row = sqlx::query(&sql)
                    .bind(slug)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::forum::forum_cat_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn list_categories(
                &self,
            ) -> aegis_core::Result<Vec<$crate::forum::ForumCategoryRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let sql = format!(
                    "SELECT {} FROM {} ORDER BY position ASC, created_at ASC;",
                    $crate::forum::CATEGORY_COLUMNS.join(", "),
                    $crate::forum::FORUM_CATEGORY_TABLE
                );
                let rows = sqlx::query(&sql)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(db_err)?;
                let mut categories = Vec::with_capacity(rows.len());
                for r in &rows {
                    categories.push($crate::forum::forum_cat_row_from_sqlx!(r));
                }
                Ok(categories)
            }

            async fn update_category(
                &self,
                cat: &$crate::forum::ForumCategoryRecord,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET slug = {}, name = {}, description = {}, position = {}, visibility = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_CATEGORY_TABLE,
                    ph(1), ph(2), ph(3), ph(4), ph(5), ph(6), ph(7)
                );
                let res = sqlx::query(&sql)
                    .bind(&cat.slug)
                    .bind(&cat.name)
                    .bind(&cat.description)
                    .bind(cat.position)
                    .bind(&cat.visibility)
                    .bind(&cat.updated_at)
                    .bind(&cat.id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn delete_category(&self, id: &str) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "DELETE FROM {} WHERE id = {};",
                    $crate::forum::FORUM_CATEGORY_TABLE,
                    ph(1)
                );
                let res = sqlx::query(&sql)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn insert_thread(
                &self,
                thread: &$crate::forum::ForumThreadRecord,
                first_post: &$crate::forum::ForumPostRecord,
            ) -> aegis_core::Result<()> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;

                let th_placeholders: Vec<String> = (1..=13).map(&ph).collect();
                let th_sql = format!(
                    "INSERT INTO {} ({}) VALUES ({});",
                    $crate::forum::FORUM_THREAD_TABLE,
                    $crate::forum::THREAD_COLUMNS.join(", "),
                    th_placeholders.join(", ")
                );

                let post_placeholders: Vec<String> = (1..=15).map(&ph).collect();
                let post_sql = format!(
                    "INSERT INTO {} ({}) VALUES ({});",
                    $crate::forum::FORUM_POST_TABLE,
                    $crate::forum::POST_COLUMNS.join(", "),
                    post_placeholders.join(", ")
                );

                let th_status = if thread.status.is_empty() {
                    "approved"
                } else {
                    thread.status.as_str()
                };
                let post_status = if first_post.status.is_empty() {
                    th_status
                } else {
                    first_post.status.as_str()
                };

                let mut tx = self.pool.begin().await.map_err(db_err)?;

                sqlx::query(&th_sql)
                    .bind(&thread.id)
                    .bind(&thread.category_id)
                    .bind(&thread.title)
                    .bind(&thread.author_id)
                    .bind(&thread.author_kind)
                    .bind(&thread.author_name)
                    .bind(th_status)
                    .bind(i64::from(thread.is_pinned))
                    .bind(i64::from(thread.is_locked))
                    .bind(thread.post_count as i64)
                    .bind(&thread.last_post_at)
                    .bind(&thread.created_at)
                    .bind(&thread.updated_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                sqlx::query(&post_sql)
                    .bind(&first_post.id)
                    .bind(&first_post.thread_id)
                    .bind(first_post.post_number as i64)
                    .bind(&first_post.author_id)
                    .bind(&first_post.author_kind)
                    .bind(&first_post.author_name)
                    .bind(&first_post.body)
                    .bind(post_status)
                    .bind(&first_post.reply_to_post_id)
                    .bind(first_post.reply_to_number.map(|n| n as i64))
                    .bind(i64::from(first_post.is_deleted))
                    .bind(&first_post.ip)
                    .bind(&first_post.user_agent)
                    .bind(&first_post.created_at)
                    .bind(&first_post.updated_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                tx.commit().await.map_err(db_err)?;
                Ok(())
            }

            async fn get_thread(
                &self,
                id: &str,
            ) -> aegis_core::Result<Option<$crate::forum::ForumThreadRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE id = {};",
                    $crate::forum::THREAD_COLUMNS.join(", "),
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1)
                );
                let row = sqlx::query(&sql)
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::forum::forum_th_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn list_threads(
                &self,
                query: &$crate::forum::ThreadListQuery,
            ) -> aegis_core::Result<Vec<$crate::forum::ForumThreadRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut conds = Vec::new();
                let mut binds = Vec::new();

                if let Some(cat_id) = &query.category_id {
                    binds.push(cat_id.clone());
                    conds.push(format!("category_id = {}", ph(binds.len())));
                }

                if let Some(status) = &query.status {
                    binds.push(status.clone());
                    conds.push(format!("status = {}", ph(binds.len())));
                }

                if let (Some(last_at), Some(bid)) = (&query.before_last_post_at, &query.before_id) {
                    let p1 = ph(binds.len() + 1);
                    let p2 = ph(binds.len() + 2);
                    let p3 = ph(binds.len() + 3);
                    conds.push(format!("(last_post_at < {} OR (last_post_at = {} AND id < {}))", p1, p2, p3));
                    binds.push(last_at.clone());
                    binds.push(last_at.clone());
                    binds.push(bid.clone());
                }

                let where_clause = if conds.is_empty() {
                    String::new()
                } else {
                    format!(" WHERE {}", conds.join(" AND "))
                };

                let limit_clause = if query.limit > 0 {
                    format!(" LIMIT {}", query.limit)
                } else {
                    " LIMIT 50".to_string()
                };
                let limit_clause = if query.offset > 0 {
                    format!("{} OFFSET {}", limit_clause, query.offset)
                } else {
                    limit_clause
                };

                let sql = format!(
                    "SELECT {} FROM {}{} ORDER BY is_pinned DESC, last_post_at DESC, id DESC{};",
                    $crate::forum::THREAD_COLUMNS.join(", "),
                    $crate::forum::FORUM_THREAD_TABLE,
                    where_clause,
                    limit_clause
                );

                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let rows = q.fetch_all(&self.pool).await.map_err(db_err)?;
                let mut threads = Vec::with_capacity(rows.len());
                for r in &rows {
                    threads.push($crate::forum::forum_th_row_from_sqlx!(r));
                }
                Ok(threads)
            }

            async fn count_threads(
                &self,
                query: &$crate::forum::ThreadListQuery,
            ) -> aegis_core::Result<u64> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut conds = Vec::new();
                let mut binds = Vec::new();
                if let Some(cat_id) = &query.category_id {
                    binds.push(cat_id.clone());
                    conds.push(format!("category_id = {}", ph(binds.len())));
                }
                if let Some(status) = &query.status {
                    binds.push(status.clone());
                    conds.push(format!("status = {}", ph(binds.len())));
                }
                let where_clause = if conds.is_empty() {
                    String::new()
                } else {
                    format!(" WHERE {}", conds.join(" AND "))
                };
                let sql = format!(
                    "SELECT COUNT(*) FROM {}{};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    where_clause
                );
                let mut q = sqlx::query_scalar::<_, i64>(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let count = q.fetch_one(&self.pool).await.map_err(db_err)?;
                Ok(count.max(0) as u64)
            }

            async fn set_thread_pinned(
                &self,
                id: &str,
                pinned: bool,
                updated_at: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET is_pinned = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1), ph(2), ph(3)
                );
                let res = sqlx::query(&sql)
                    .bind(i64::from(pinned))
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn set_thread_locked(
                &self,
                id: &str,
                locked: bool,
                updated_at: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET is_locked = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1), ph(2), ph(3)
                );
                let res = sqlx::query(&sql)
                    .bind(i64::from(locked))
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn set_thread_status(
                &self,
                id: &str,
                status: &str,
                updated_at: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut tx = self.pool.begin().await.map_err(db_err)?;

                let sql = format!(
                    "UPDATE {} SET status = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1), ph(2), ph(3)
                );
                let res = sqlx::query(&sql)
                    .bind(status)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                if res.rows_affected() == 0 {
                    return Ok(false);
                }

                // 1 番目のレス（スレッド本文）も同じ状態に揃える
                let post_sql = format!(
                    "UPDATE {} SET status = {}, updated_at = {} WHERE thread_id = {} AND post_number = 1;",
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1), ph(2), ph(3)
                );
                sqlx::query(&post_sql)
                    .bind(status)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                tx.commit().await.map_err(db_err)?;
                Ok(true)
            }

            async fn delete_thread(&self, id: &str) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut tx = self.pool.begin().await.map_err(db_err)?;

                let del_posts_sql = format!(
                    "DELETE FROM {} WHERE thread_id = {};",
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1)
                );
                sqlx::query(&del_posts_sql)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                let del_th_sql = format!(
                    "DELETE FROM {} WHERE id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1)
                );
                let res = sqlx::query(&del_th_sql)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                tx.commit().await.map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn insert_post(
                &self,
                post: &mut $crate::forum::ForumPostRecord,
                reply: Option<$crate::forum::ReplyGuard>,
            ) -> aegis_core::Result<u64> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;

                let mut tx = self.pool.begin().await.map_err(db_err)?;

                // スレッドの post_count をインクリメント。返信なら、ロック済みのスレッドには足さず、
                // 上限に達したら同じ文でロックする（スレッドの行のロックの中で決まるので、同時の返信でもずれない）
                let inc_sql = match reply {
                    // `is_locked` を先に書く。MySQL は SET を左から順に評価し、後ろの式は前で書き換えた値を
                    // 見るので、`post_count` を先に増やすと 1 件手前でロックしてしまう（PostgreSQL・SQLite は
                    // どの式も更新前の値を見る）
                    Some(guard) => format!(
                        "UPDATE {} SET \
                         is_locked = CASE WHEN {} > 0 AND post_count + 1 >= {} THEN 1 ELSE is_locked END, \
                         post_count = post_count + 1, last_post_at = {}, updated_at = {} \
                         WHERE id = {} AND is_locked = 0;",
                        $crate::forum::FORUM_THREAD_TABLE,
                        guard.auto_lock_post_count, guard.auto_lock_post_count, ph(1), ph(2), ph(3)
                    ),
                    None => format!(
                        "UPDATE {} SET post_count = post_count + 1, last_post_at = {}, updated_at = {} WHERE id = {};",
                        $crate::forum::FORUM_THREAD_TABLE,
                        ph(1), ph(2), ph(3)
                    ),
                };
                let inc_res = sqlx::query(&inc_sql)
                    .bind(&post.created_at)
                    .bind(&post.updated_at)
                    .bind(&post.thread_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                if inc_res.rows_affected() == 0 {
                    if reply.is_some() {
                        let exists_sql = format!(
                            "SELECT COUNT(*) FROM {} WHERE id = {};",
                            $crate::forum::FORUM_THREAD_TABLE,
                            ph(1)
                        );
                        let exists: i64 = sqlx::query_scalar(&exists_sql)
                            .bind(&post.thread_id)
                            .fetch_one(&mut *tx)
                            .await
                            .map_err(db_err)?;
                        if exists > 0 {
                            return Err(aegis_core::AegisError::PermissionDenied(
                                "Thread is locked".to_string(),
                            ));
                        }
                    }
                    return Err(aegis_core::AegisError::NotFound(format!(
                        "Thread {} not found",
                        post.thread_id
                    )));
                }

                // 更新後の post_count を取得
                let count_sql = format!(
                    "SELECT post_count FROM {} WHERE id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1)
                );
                let post_count: i64 = sqlx::query_scalar(&count_sql)
                    .bind(&post.thread_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_err)?;

                post.post_number = post_count as u64;
                let post_status = if post.status.is_empty() {
                    "approved"
                } else {
                    post.status.as_str()
                };

                let post_placeholders: Vec<String> = (1..=15).map(&ph).collect();
                let insert_sql = format!(
                    "INSERT INTO {} ({}) VALUES ({});",
                    $crate::forum::FORUM_POST_TABLE,
                    $crate::forum::POST_COLUMNS.join(", "),
                    post_placeholders.join(", ")
                );

                sqlx::query(&insert_sql)
                    .bind(&post.id)
                    .bind(&post.thread_id)
                    .bind(post.post_number as i64)
                    .bind(&post.author_id)
                    .bind(&post.author_kind)
                    .bind(&post.author_name)
                    .bind(&post.body)
                    .bind(post_status)
                    .bind(&post.reply_to_post_id)
                    .bind(post.reply_to_number.map(|n| n as i64))
                    .bind(i64::from(post.is_deleted))
                    .bind(&post.ip)
                    .bind(&post.user_agent)
                    .bind(&post.created_at)
                    .bind(&post.updated_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;

                tx.commit().await.map_err(db_err)?;
                Ok(post.post_number)
            }

            async fn get_post(
                &self,
                id: &str,
            ) -> aegis_core::Result<Option<$crate::forum::ForumPostRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE id = {};",
                    $crate::forum::POST_COLUMNS.join(", "),
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1)
                );
                let row = sqlx::query(&sql)
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::forum::forum_post_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn list_posts(
                &self,
                query: &$crate::forum::PostListQuery,
            ) -> aegis_core::Result<Vec<$crate::forum::ForumPostRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut conds = Vec::new();
                let mut binds = vec![query.thread_id.clone()];
                conds.push(format!("thread_id = {}", ph(1)));

                if let Some(status) = &query.status {
                    binds.push(status.clone());
                    conds.push(format!("status = {}", ph(binds.len())));
                }

                if query.after_post_number > 0 {
                    conds.push(format!("post_number > {}", query.after_post_number));
                }

                let where_clause = format!(" WHERE {}", conds.join(" AND "));
                let limit_clause = if query.limit > 0 {
                    format!(" LIMIT {}", query.limit)
                } else {
                    " LIMIT 100".to_string()
                };
                let limit_clause = if query.offset > 0 {
                    format!("{} OFFSET {}", limit_clause, query.offset)
                } else {
                    limit_clause
                };

                let sql = format!(
                    "SELECT {} FROM {}{} ORDER BY post_number ASC{};",
                    $crate::forum::POST_COLUMNS.join(", "),
                    $crate::forum::FORUM_POST_TABLE,
                    where_clause,
                    limit_clause
                );

                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let rows = q.fetch_all(&self.pool).await.map_err(db_err)?;
                let mut posts = Vec::with_capacity(rows.len());
                for r in &rows {
                    posts.push($crate::forum::forum_post_row_from_sqlx!(r));
                }
                Ok(posts)
            }

            async fn count_posts(
                &self,
                query: &$crate::forum::PostListQuery,
            ) -> aegis_core::Result<u64> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut conds = vec![format!("thread_id = {}", ph(1))];
                let mut binds = vec![query.thread_id.clone()];
                if let Some(status) = &query.status {
                    binds.push(status.clone());
                    conds.push(format!("status = {}", ph(binds.len())));
                }
                let sql = format!(
                    "SELECT COUNT(*) FROM {} WHERE {};",
                    $crate::forum::FORUM_POST_TABLE,
                    conds.join(" AND ")
                );
                let mut q = sqlx::query_scalar::<_, i64>(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let count = q.fetch_one(&self.pool).await.map_err(db_err)?;
                Ok(count.max(0) as u64)
            }

            async fn set_post_status(
                &self,
                id: &str,
                status: &str,
                updated_at: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET status = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1), ph(2), ph(3)
                );
                let res = sqlx::query(&sql)
                    .bind(status)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn delete_post(&self, id: &str, updated_at: &str) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                // ソフトデリート（is_deleted = 1）
                let sql = format!(
                    "UPDATE {} SET is_deleted = 1, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1), ph(2)
                );
                let res = sqlx::query(&sql)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn has_approved_forum_post(
                &self,
                author_name: &str,
                author: Option<(&str, &str)>,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let count: i64 = if let Some((kind, id)) = author {
                    let sql = format!(
                        "SELECT COUNT(*) FROM {} WHERE status = 'approved' AND is_deleted = 0 \
                         AND author_kind = {} AND author_id = {};",
                        $crate::forum::FORUM_POST_TABLE,
                        ph(1),
                        ph(2)
                    );
                    sqlx::query_scalar(&sql)
                        .bind(kind)
                        .bind(id)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(db_err)?
                } else {
                    let sql = format!(
                        "SELECT COUNT(*) FROM {} WHERE status = 'approved' AND is_deleted = 0 \
                         AND author_id IS NULL AND author_name = {};",
                        $crate::forum::FORUM_POST_TABLE,
                        ph(1)
                    );
                    sqlx::query_scalar(&sql)
                        .bind(author_name)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(db_err)?
                };
                Ok(count > 0)
            }

            async fn anonymize_member_forum_posts(
                &self,
                member_id: &str,
            ) -> aegis_core::Result<u64> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let threads = format!(
                    "UPDATE {} SET author_id = NULL, author_kind = NULL, author_name = '' \
                     WHERE author_kind = 'member' AND author_id = {};",
                    $crate::forum::FORUM_THREAD_TABLE,
                    ph(1)
                );
                let posts = format!(
                    "UPDATE {} SET author_id = NULL, author_kind = NULL, author_name = '', \
                     ip = NULL, user_agent = NULL \
                     WHERE author_kind = 'member' AND author_id = {};",
                    $crate::forum::FORUM_POST_TABLE,
                    ph(1)
                );
                let mut total = 0;
                for sql in [threads, posts] {
                    total += sqlx::query(&sql)
                        .bind(member_id)
                        .execute(&self.pool)
                        .await
                        .map_err(db_err)?
                        .rows_affected();
                }
                Ok(total)
            }

            async fn count_member_forum_posts(
                &self,
                member_id: &str,
            ) -> aegis_core::Result<(u64, u64)> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let mut counts = [0u64; 2];
                for (slot, table) in counts.iter_mut().zip([
                    $crate::forum::FORUM_THREAD_TABLE,
                    $crate::forum::FORUM_POST_TABLE,
                ]) {
                    let sql = format!(
                        "SELECT COUNT(*) FROM {} WHERE author_kind = 'member' AND author_id = {};",
                        table,
                        ph(1)
                    );
                    let count: i64 = sqlx::query_scalar(&sql)
                        .bind(member_id)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(db_err)?;
                    *slot = count.max(0) as u64;
                }
                Ok((counts[0], counts[1]))
            }

            async fn insert_report(
                &self,
                report: &$crate::forum::ForumReportRecord,
            ) -> aegis_core::Result<()> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let placeholders: Vec<String> = (1..=11).map(&ph).collect();
                let sql = format!(
                    "INSERT INTO {} ({}) VALUES ({});",
                    $crate::forum::FORUM_REPORT_TABLE,
                    $crate::forum::REPORT_COLUMNS.join(", "),
                    placeholders.join(", ")
                );
                sqlx::query(&sql)
                    .bind(&report.id)
                    .bind(&report.target_type)
                    .bind(&report.target_id)
                    .bind(&report.thread_id)
                    .bind(&report.reason)
                    .bind(&report.reporter_id)
                    .bind(&report.reporter_ip)
                    .bind(&report.status)
                    .bind(&report.resolved_by)
                    .bind(&report.created_at)
                    .bind(&report.updated_at)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }

            async fn get_report(
                &self,
                id: &str,
            ) -> aegis_core::Result<Option<$crate::forum::ForumReportRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE id = {};",
                    $crate::forum::REPORT_COLUMNS.join(", "),
                    $crate::forum::FORUM_REPORT_TABLE,
                    ph(1)
                );
                let row = sqlx::query(&sql)
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::forum::forum_rep_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn list_reports(
                &self,
                status: Option<&str>,
                limit: u64,
            ) -> aegis_core::Result<Vec<$crate::forum::ForumReportRecord>> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let limit_val = if limit > 0 { limit } else { 100 };
                let rows = if let Some(s) = status.filter(|s| !s.is_empty()) {
                    let sql = format!(
                        "SELECT {} FROM {} WHERE status = {} ORDER BY created_at DESC LIMIT {};",
                        $crate::forum::REPORT_COLUMNS.join(", "),
                        $crate::forum::FORUM_REPORT_TABLE,
                        ph(1),
                        limit_val
                    );
                    sqlx::query(&sql)
                        .bind(s)
                        .fetch_all(&self.pool)
                        .await
                        .map_err(db_err)?
                } else {
                    let sql = format!(
                        "SELECT {} FROM {} ORDER BY created_at DESC LIMIT {};",
                        $crate::forum::REPORT_COLUMNS.join(", "),
                        $crate::forum::FORUM_REPORT_TABLE,
                        limit_val
                    );
                    sqlx::query(&sql)
                        .fetch_all(&self.pool)
                        .await
                        .map_err(db_err)?
                };
                let mut reports = Vec::with_capacity(rows.len());
                for r in &rows {
                    reports.push($crate::forum::forum_rep_row_from_sqlx!(r));
                }
                Ok(reports)
            }

            async fn set_report_status(
                &self,
                id: &str,
                status: &str,
                resolved_by: Option<&str>,
                updated_at: &str,
            ) -> aegis_core::Result<bool> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET status = {}, resolved_by = {}, updated_at = {} WHERE id = {};",
                    $crate::forum::FORUM_REPORT_TABLE,
                    ph(1), ph(2), ph(3), ph(4)
                );
                let res = sqlx::query(&sql)
                    .bind(status)
                    .bind(resolved_by)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }
        }
    };
}
pub(crate) use impl_forum_storage;
