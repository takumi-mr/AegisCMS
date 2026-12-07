//! 会員テーブル（`_aegis_members`）とストレージ。
//! AegisCMS の管理ユーザー（`_aegis_users`）とは完全に別管理の、EC 会員アカウント。

use aegis_core::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// 会員テーブル名
pub const MEMBER_TABLE: &str = "_aegis_members";

/// INSERT / SELECT で使う会員テーブルのカラム（順序固定）
pub const MEMBER_COLUMNS: [&str; 14] = [
    "id",
    "email",
    "password_hash",
    "name",
    "nickname",
    "avatar_key",
    "phone",
    "status",
    "level",
    "shipping_address_json",
    "created_at",
    "updated_at",
    "last_login_at",
    "i18n_locale",
];

/// 権限レベルの既定値（古いバックアップの会員、レベルを決めていない会員）
pub fn default_level() -> String {
    "free".to_string()
}

/// 会員（`_aegis_members` の 1 行）
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MemberRecord {
    pub id: String,
    /// メールアドレス（小文字正規化済み、一意）
    pub email: String,
    pub password_hash: String,
    pub name: String,
    /// 公開名（掲示板・レビューに出す名前）。`name` は配送先にも使う本名なので、別に持つ。
    /// 未設定なら `None`（古いバックアップにも無い）
    #[serde(default)]
    pub nickname: Option<String>,
    /// アバター画像のストレージキー（`avatars/...`）。未設定なら `None`（古いバックアップにも無い）
    #[serde(default)]
    pub avatar_key: Option<String>,
    pub phone: Option<String>,
    /// `active` / `suspended`
    pub status: String,
    /// 権限レベル（`[members].levels` のどれか。有料メンバー限定の閲覧制御。docs/members.md 15）。
    /// 古いバックアップには無いので `free`
    #[serde(default = "default_level")]
    pub level: String,
    /// 既定の配送先住所 (`ShippingAddress` の JSON)
    pub shipping_address_json: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_login_at: Option<String>,
    /// 会員の言語（登録したときの URL の言語。メールの言語になる。原文の言語・多言語対応が無効なら空文字。列は `i18n_locale`）
    #[serde(default)]
    pub locale: String,
}

/// `list_member_avatar_keys` が 1 回の SELECT で引く ID の数（バインド変数の上限に収める）
pub const AVATAR_KEYS_CHUNK: usize = 500;

/// 会員の INSERT 文
pub fn build_member_insert(placeholder: impl Fn(usize) -> String) -> String {
    let placeholders: Vec<String> = (1..=MEMBER_COLUMNS.len()).map(placeholder).collect();
    format!(
        "INSERT INTO {} ({}) VALUES ({});",
        MEMBER_TABLE,
        MEMBER_COLUMNS.join(", "),
        placeholders.join(", ")
    )
}

/// sqlx の行を `MemberRecord` に変換する
macro_rules! member_row_from_sqlx {
    ($row:expr) => {{
        let row = $row;
        let get = |e: sqlx::Error| aegis_core::AegisError::Database(e.to_string());
        $crate::members::MemberRecord {
            id: row.try_get("id").map_err(get)?,
            email: row.try_get("email").map_err(get)?,
            password_hash: row.try_get("password_hash").map_err(get)?,
            name: row.try_get("name").map_err(get)?,
            nickname: row.try_get("nickname").map_err(get)?,
            avatar_key: row.try_get("avatar_key").map_err(get)?,
            phone: row.try_get("phone").map_err(get)?,
            status: row.try_get("status").map_err(get)?,
            level: row.try_get("level").map_err(get)?,
            shipping_address_json: row.try_get("shipping_address_json").map_err(get)?,
            created_at: row.try_get("created_at").map_err(get)?,
            updated_at: row.try_get("updated_at").map_err(get)?,
            last_login_at: row.try_get("last_login_at").map_err(get)?,
            locale: row.try_get::<String, _>("i18n_locale").unwrap_or_default(),
        }
    }};
}
pub(crate) use member_row_from_sqlx;

/// 会員の行のうち、変える列だけ（`None` の列は変えない）。`Option<Option<_>>` の列は `Some(None)` で空にする。
///
/// 読んだ行を全列書き戻すと、読んでから書くまでの間の別の変更（管理者による停止・ランクの変更など）を
/// 古い値で消してしまう。会員の行を変えるときは、変える列だけをこれで書く
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberChanges {
    pub password_hash: Option<String>,
    pub name: Option<String>,
    pub nickname: Option<Option<String>>,
    pub avatar_key: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub status: Option<String>,
    pub level: Option<String>,
    pub shipping_address_json: Option<Option<String>>,
}

impl MemberChanges {
    /// 変える列と値（`updated_at` は含まない）
    pub(crate) fn columns(&self) -> Vec<(&'static str, Option<String>)> {
        let mut columns = Vec::new();
        if let Some(v) = &self.password_hash {
            columns.push(("password_hash", Some(v.clone())));
        }
        if let Some(v) = &self.name {
            columns.push(("name", Some(v.clone())));
        }
        if let Some(v) = &self.nickname {
            columns.push(("nickname", v.clone()));
        }
        if let Some(v) = &self.avatar_key {
            columns.push(("avatar_key", v.clone()));
        }
        if let Some(v) = &self.phone {
            columns.push(("phone", v.clone()));
        }
        if let Some(v) = &self.status {
            columns.push(("status", Some(v.clone())));
        }
        if let Some(v) = &self.level {
            columns.push(("level", Some(v.clone())));
        }
        if let Some(v) = &self.shipping_address_json {
            columns.push(("shipping_address_json", v.clone()));
        }
        columns
    }
}

/// 列を限った会員の UPDATE 文。バインド順は、`columns` の値、updated_at、id、（`with_status` なら）status
pub fn build_member_partial_update(
    columns: &[&str],
    with_status: bool,
    placeholder: impl Fn(usize) -> String,
) -> String {
    let mut sets: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(i, column)| format!("{} = {}", column, placeholder(i + 1)))
        .collect();
    let n = columns.len();
    sets.push(format!("updated_at = {}", placeholder(n + 1)));
    let status_clause = if with_status {
        format!(" AND status = {}", placeholder(n + 3))
    } else {
        String::new()
    };
    format!(
        "UPDATE {} SET {} WHERE id = {}{};",
        MEMBER_TABLE,
        sets.join(", "),
        placeholder(n + 2),
        status_clause
    )
}

/// 会員の保存（`DatabaseAdapter` のスーパートレイト）
#[async_trait]
pub trait MemberStorage: Send + Sync {
    async fn insert_member(&self, member: &MemberRecord) -> Result<()>;
    async fn get_member_by_id(&self, id: &str) -> Result<Option<MemberRecord>>;
    async fn get_member_by_email(&self, email: &str) -> Result<Option<MemberRecord>>;
    /// 会員の行の、`changes` の列だけを変える。`require_status` を渡すと、今の状態がそれのときだけ変える
    /// （停止された会員の自己更新や、確認待ちでなくなった会員の確認を断るため）。変えたら `true`
    async fn update_member_fields(
        &self,
        id: &str,
        changes: &MemberChanges,
        updated_at: &str,
        require_status: Option<&str>,
    ) -> Result<bool>;
    async fn update_member_last_login(&self, id: &str, last_login_at: &str) -> Result<()>;
    async fn list_members(&self, limit: u64, offset: u64) -> Result<(Vec<MemberRecord>, u64)>;
    async fn set_member_status(&self, id: &str, status: &str, updated_at: &str) -> Result<()>;
    async fn delete_member(&self, id: &str) -> Result<bool>;
    /// 会員 ID の一覧から、アバター画像のある会員の（ID, `avatar_key`）をまとめて引く。掲示板・レビューの表示用
    async fn list_member_avatar_keys(&self, ids: &[String]) -> Result<Vec<(String, String)>>;
}

/// `MemberStorage` の実装マクロ
macro_rules! impl_member_storage {
    ($adapter:ty, $ph:expr, $label:literal) => {
        #[async_trait::async_trait]
        impl $crate::members::MemberStorage for $adapter {
            async fn insert_member(
                &self,
                c: &$crate::members::MemberRecord,
            ) -> aegis_core::Result<()> {
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                sqlx::query(&$crate::members::build_member_insert($ph))
                    .bind(&c.id)
                    .bind(&c.email)
                    .bind(&c.password_hash)
                    .bind(&c.name)
                    .bind(&c.nickname)
                    .bind(&c.avatar_key)
                    .bind(&c.phone)
                    .bind(&c.status)
                    .bind(&c.level)
                    .bind(&c.shipping_address_json)
                    .bind(&c.created_at)
                    .bind(&c.updated_at)
                    .bind(&c.last_login_at)
                    .bind(&c.locale)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }

            async fn get_member_by_id(
                &self,
                id: &str,
            ) -> aegis_core::Result<Option<$crate::members::MemberRecord>> {
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE id = {};",
                    $crate::members::MEMBER_COLUMNS.join(", "),
                    $crate::members::MEMBER_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let row = sqlx::query(&sql)
                    .bind(id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::members::member_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn get_member_by_email(
                &self,
                email: &str,
            ) -> aegis_core::Result<Option<$crate::members::MemberRecord>> {
                let ph = $ph;
                let sql = format!(
                    "SELECT {} FROM {} WHERE email = {};",
                    $crate::members::MEMBER_COLUMNS.join(", "),
                    $crate::members::MEMBER_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let row = sqlx::query(&sql)
                    .bind(email)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(db_err)?;
                match row {
                    Some(r) => Ok(Some($crate::members::member_row_from_sqlx!(&r))),
                    None => Ok(None),
                }
            }

            async fn update_member_fields(
                &self,
                id: &str,
                changes: &$crate::members::MemberChanges,
                updated_at: &str,
                require_status: Option<&str>,
            ) -> aegis_core::Result<bool> {
                let columns = changes.columns();
                let names: Vec<&str> = columns.iter().map(|(name, _)| *name).collect();
                let sql = $crate::members::build_member_partial_update(
                    &names,
                    require_status.is_some(),
                    $ph,
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let mut query = sqlx::query(&sql);
                for (_, value) in &columns {
                    query = query.bind(value.clone());
                }
                query = query.bind(updated_at).bind(id);
                if let Some(status) = require_status {
                    query = query.bind(status);
                }
                let res = query.execute(&self.pool).await.map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }

            async fn update_member_last_login(
                &self,
                id: &str,
                last_login_at: &str,
            ) -> aegis_core::Result<()> {
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET last_login_at = {} WHERE id = {};",
                    $crate::members::MEMBER_TABLE,
                    ph(1), ph(2)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                sqlx::query(&sql)
                    .bind(last_login_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }

            async fn list_members(
                &self,
                limit: u64,
                offset: u64,
            ) -> aegis_core::Result<(Vec<$crate::members::MemberRecord>, u64)> {
                let ph = $ph;
                let count_sql = format!("SELECT COUNT(*) FROM {};", $crate::members::MEMBER_TABLE);
                let select_sql = format!(
                    "SELECT {} FROM {} ORDER BY created_at DESC LIMIT {} OFFSET {};",
                    $crate::members::MEMBER_COLUMNS.join(", "),
                    $crate::members::MEMBER_TABLE,
                    ph(1), ph(2)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));

                let total_i64: i64 = sqlx::query_scalar(&count_sql)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(db_err)?;
                let total = total_i64.max(0) as u64;

                let rows = sqlx::query(&select_sql)
                    .bind(limit as i64)
                    .bind(offset as i64)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(db_err)?;

                let mut records = Vec::with_capacity(rows.len());
                for r in &rows {
                    records.push($crate::members::member_row_from_sqlx!(r));
                }

                Ok((records, total))
            }

            async fn list_member_avatar_keys(
                &self,
                ids: &[String],
            ) -> aegis_core::Result<Vec<(String, String)>> {
                use sqlx::Row;
                let ph = $ph;
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let mut found = Vec::new();
                // バインド変数の上限に収まるよう、まとめて引く数を区切る
                for chunk in ids.chunks($crate::members::AVATAR_KEYS_CHUNK) {
                    let placeholders: Vec<String> = (1..=chunk.len()).map(&ph).collect();
                    let sql = format!(
                        "SELECT id, avatar_key FROM {} WHERE avatar_key IS NOT NULL AND id IN ({});",
                        $crate::members::MEMBER_TABLE,
                        placeholders.join(", ")
                    );
                    let mut query = sqlx::query(&sql);
                    for id in chunk {
                        query = query.bind(id);
                    }
                    let rows = query.fetch_all(&self.pool).await.map_err(db_err)?;
                    for row in &rows {
                        found.push((
                            row.try_get("id").map_err(db_err)?,
                            row.try_get("avatar_key").map_err(db_err)?,
                        ));
                    }
                }
                Ok(found)
            }

            async fn set_member_status(
                &self,
                id: &str,
                status: &str,
                updated_at: &str,
            ) -> aegis_core::Result<()> {
                let ph = $ph;
                let sql = format!(
                    "UPDATE {} SET status = {}, updated_at = {} WHERE id = {};",
                    $crate::members::MEMBER_TABLE,
                    ph(1), ph(2), ph(3)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                sqlx::query(&sql)
                    .bind(status)
                    .bind(updated_at)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(())
            }

            async fn delete_member(&self, id: &str) -> aegis_core::Result<bool> {
                let ph = $ph;
                let sql = format!(
                    "DELETE FROM {} WHERE id = {};",
                    $crate::members::MEMBER_TABLE,
                    ph(1)
                );
                let db_err =
                    |e: sqlx::Error| aegis_core::AegisError::Database(format!("{}: {}", $label, e));
                let res = sqlx::query(&sql)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(db_err)?;
                Ok(res.rows_affected() > 0)
            }
        }
    };
}
pub(crate) use impl_member_storage;
