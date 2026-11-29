use aegis_core::time::TimestampExt;
use aegis_core::{AegisError, Result};
use jiff::Timestamp;
use uuid::Uuid;

use super::password::hash_password;
use super::ROLES;
use aegis_db::{DatabaseAdapter, UserRecord};

/// ローカルユーザー作成時の入力
#[derive(Debug, Clone)]
pub struct NewUser {
    pub username: String,
    pub password: String,
    pub role: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
}

pub(crate) fn now() -> String {
    Timestamp::now().to_rfc3339_secs()
}

pub(crate) fn validate_role(role: &str) -> Result<()> {
    if ROLES.contains(&role) {
        Ok(())
    } else {
        Err(AegisError::Validation(format!(
            "Unknown role '{}' (expected one of: {})",
            role,
            ROLES.join(", ")
        )))
    }
}

pub(crate) fn validate_username(username: &str) -> Result<()> {
    let valid = !username.is_empty()
        && username.len() <= 64
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'));
    if valid {
        Ok(())
    } else {
        Err(AegisError::Validation(
            "Username must be 1-64 characters of letters, digits, '.', '_', '-' or '@'".to_string(),
        ))
    }
}

async fn find_user(db: &dyn DatabaseAdapter, username: &str) -> Result<UserRecord> {
    db.get_user_by_username(username)
        .await?
        .ok_or_else(|| AegisError::NotFound(format!("User '{}' does not exist", username)))
}

/// ローカルユーザーを作成する（パスワードは Argon2id でハッシュして保存）
pub async fn create_user(db: &dyn DatabaseAdapter, new_user: NewUser) -> Result<UserRecord> {
    let username = new_user.username.trim().to_string();
    validate_username(&username)?;
    validate_role(&new_user.role)?;
    ensure_username_free(db, &username).await?;
    let password_hash = hash_password(&new_user.password)?;
    insert_new_user(
        db,
        NewUser {
            username,
            ..new_user
        },
        password_hash,
        false,
        false,
    )
    .await
}

/// ユーザー名がまだ使われていないことを確かめる
pub(crate) async fn ensure_username_free(db: &dyn DatabaseAdapter, username: &str) -> Result<()> {
    if db.get_user_by_username(username).await?.is_some() {
        return Err(AegisError::Validation(format!(
            "User '{}' already exists",
            username
        )));
    }
    Ok(())
}

/// メールアドレスが使われているときのエラーの文言
pub const EMAIL_TAKEN_MESSAGE: &str = "This email address is already used by another account";

/// `email` を、`except_id` のユーザー以外が使っていないか確かめる（大文字・小文字は区別しない。未設定は
/// 何人でもよい）。使われていれば `Validation`。DB の一意の索引（手順 0008）でも守るので、同時の作成は
/// どちらかが保存の時点で断られる
pub async fn ensure_email_free(
    db: &dyn DatabaseAdapter,
    email: Option<&str>,
    except_id: Option<&str>,
) -> Result<()> {
    let Some(email) = email.map(str::trim).filter(|e| !e.is_empty()) else {
        return Ok(());
    };
    let taken = db.list_users().await?.iter().any(|u| {
        Some(u.id.as_str()) != except_id
            && u.email
                .as_deref()
                .is_some_and(|e| e.trim().eq_ignore_ascii_case(email))
    });
    if taken {
        return Err(AegisError::Validation(EMAIL_TAKEN_MESSAGE.to_string()));
    }
    Ok(())
}

/// 保存に失敗したとき、メールアドレスの重複（DB の一意の索引）なら `Validation` にする
async fn email_conflict_or(
    db: &dyn DatabaseAdapter,
    email: Option<&str>,
    except_id: Option<&str>,
    error: AegisError,
) -> AegisError {
    match ensure_email_free(db, email, except_id).await {
        Err(taken @ AegisError::Validation(_)) => taken,
        _ => error,
    }
}

/// 検証済みの入力（`new_user.password` は使わず、ハッシュ済みの `password_hash`）でユーザーを保存する。
/// メールアドレスがほかのユーザーに使われていれば `Validation`
pub async fn insert_new_user(
    db: &dyn DatabaseAdapter,
    new_user: NewUser,
    password_hash: String,
    disabled: bool,
    pending_approval: bool,
) -> Result<UserRecord> {
    let now = now();
    let user = UserRecord {
        id: Uuid::new_v4().to_string(),
        username: new_user.username,
        email: new_user.email.filter(|s| !s.trim().is_empty()),
        display_name: new_user.display_name.filter(|s| !s.trim().is_empty()),
        role: new_user.role,
        password_hash,
        disabled,
        avatar_key: None,
        created_at: now.clone(),
        updated_at: now,
        pending_approval,
        totp_secret: None,
        totp_enabled: false,
        backup_codes: None,
    };
    ensure_email_free(db, user.email.as_deref(), None).await?;
    if let Err(e) = db.insert_user(&user).await {
        return Err(email_conflict_or(db, user.email.as_deref(), None, e).await);
    }
    Ok(user)
}

/// パスワードを変更する
pub async fn set_password(db: &dyn DatabaseAdapter, username: &str, password: &str) -> Result<()> {
    let mut user = find_user(db, username).await?;
    user.password_hash = hash_password(password)?;
    user.updated_at = now();
    db.update_user(&user).await
}

/// ロールを変更する（既存のセッションには反映されず、次回ログインから有効）
pub async fn set_role(db: &dyn DatabaseAdapter, username: &str, role: &str) -> Result<()> {
    validate_role(role)?;
    let mut user = find_user(db, username).await?;
    user.role = role.to_string();
    user.updated_at = now();
    db.update_user(&user).await
}

/// アカウントを無効化 / 有効化する（既存のセッションは失効しない）
pub async fn set_disabled(db: &dyn DatabaseAdapter, username: &str, disabled: bool) -> Result<()> {
    let mut user = find_user(db, username).await?;
    user.disabled = disabled;
    user.updated_at = now();
    db.update_user(&user).await
}

/// 二段階認証を有効化し、シークレットとバックアップコードを保存する
pub async fn enable_2fa(
    db: &dyn DatabaseAdapter,
    username: &str,
    secret: &str,
    backup_codes_json: &str,
) -> Result<UserRecord> {
    let mut user = find_user(db, username).await?;
    user.totp_secret = Some(secret.to_string());
    user.totp_enabled = true;
    user.backup_codes = Some(backup_codes_json.to_string());
    user.updated_at = now();
    db.update_user(&user).await?;
    Ok(user)
}

/// 二段階認証を無効化する
pub async fn disable_2fa(db: &dyn DatabaseAdapter, username: &str) -> Result<UserRecord> {
    let mut user = find_user(db, username).await?;
    user.totp_secret = None;
    user.totp_enabled = false;
    user.backup_codes = None;
    user.updated_at = now();
    db.update_user(&user).await?;
    Ok(user)
}

/// バックアップコード消費後に残りのバックアップコードリストを更新する
pub async fn update_backup_codes(
    db: &dyn DatabaseAdapter,
    username: &str,
    backup_codes_json: &str,
) -> Result<()> {
    let mut user = find_user(db, username).await?;
    user.backup_codes = Some(backup_codes_json.to_string());
    user.updated_at = now();
    db.update_user(&user).await
}

/// API（Admin Studio のユーザー管理・プロフィール）からの変更。`None` の項目は変更しない。
/// `email` / `display_name` は空文字（空白のみ）で削除する
#[derive(Debug, Clone, Default)]
pub struct UserChanges {
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub role: Option<String>,
    pub disabled: Option<bool>,
    pub password: Option<String>,
    pub pending_approval: Option<bool>,
}

fn optional_text(value: String) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn is_active_admin(user: &UserRecord) -> bool {
    user.role == "admin" && !user.disabled
}

/// 管理者が減りうる変更（降格・無効化・削除）を 1 つずつにするロック。「ほかに有効な admin がいるか」を
/// 確かめてから書くまでの間に、別の admin も同時に外されて、有効な admin が 0 人になるのを防ぐ。
/// 1 つのサーバーの中で効く（複数台で同時に別々の admin を外す操作は防げない。docs/authentication.md）
static ADMIN_CHANGE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `user` が有効な admin でなくなる（降格・無効化・削除）とき、ほかに有効な admin が残るかを確かめる。
/// API から全員を締め出せないようにする（CLI の `aegis-server user role` などは復旧用に確かめない）
async fn ensure_other_admin(db: &dyn DatabaseAdapter, user: &UserRecord) -> Result<()> {
    if !is_active_admin(user) {
        return Ok(());
    }
    let others = db
        .list_users()
        .await?
        .iter()
        .filter(|u| u.id != user.id && is_active_admin(u))
        .count();
    if others == 0 {
        return Err(AegisError::Validation(
            "At least one active admin must remain".to_string(),
        ));
    }
    Ok(())
}

/// ユーザーの属性をまとめて変更する（ロール・無効化は既存のセッションには反映されない）
pub async fn update_user(
    db: &dyn DatabaseAdapter,
    username: &str,
    changes: UserChanges,
) -> Result<UserRecord> {
    // Argon2 のハッシュ化（数百 ms）は、管理者の数を確かめる前に済ませる（確かめてから書くまでを短くする）
    let password_hash = match &changes.password {
        Some(password) => {
            let password = password.clone();
            Some(
                tokio::task::spawn_blocking(move || hash_password(&password))
                    .await
                    .map_err(|e| {
                        AegisError::Internal(format!("Password hashing task failed: {}", e))
                    })??,
            )
        }
        None => None,
    };
    // 管理者が減りうる変更（降格・無効化）は 1 つずつ行い、読むのもロックの中で行う
    let _admin_guard = if changes.role.is_some() || changes.disabled == Some(true) {
        Some(ADMIN_CHANGE_LOCK.lock().await)
    } else {
        None
    };
    let current = find_user(db, username).await?;
    let mut user = current.clone();
    if let Some(email) = changes.email {
        user.email = optional_text(email);
        if user.email != current.email {
            ensure_email_free(db, user.email.as_deref(), Some(&current.id)).await?;
        }
    }
    if let Some(display_name) = changes.display_name {
        user.display_name = optional_text(display_name);
    }
    if let Some(role) = changes.role {
        validate_role(&role)?;
        user.role = role;
    }
    if let Some(disabled) = changes.disabled {
        user.disabled = disabled;
    }
    if let Some(pending_approval) = changes.pending_approval {
        user.pending_approval = pending_approval;
    } else if changes.disabled == Some(false) && current.pending_approval {
        // 有効化された場合、未承認状態なら自動的に承認済みに遷移
        user.pending_approval = false;
    }
    if is_active_admin(&current) && !is_active_admin(&user) {
        ensure_other_admin(db, &current).await?;
    }
    if let Some(password_hash) = password_hash {
        user.password_hash = password_hash;
    }
    if user != current {
        user.updated_at = now();
        if let Err(e) = db.update_user(&user).await {
            return Err(email_conflict_or(db, user.email.as_deref(), Some(&current.id), e).await);
        }
    }
    Ok(user)
}

/// アバター画像のストレージキーを設定（`None` で解除）し、更新後のユーザーと以前のキーを返す
pub async fn set_avatar(
    db: &dyn DatabaseAdapter,
    username: &str,
    avatar_key: Option<String>,
) -> Result<(UserRecord, Option<String>)> {
    let mut user = find_user(db, username).await?;
    let previous = std::mem::replace(&mut user.avatar_key, avatar_key);
    user.updated_at = now();
    db.update_user(&user).await?;
    Ok((user, previous))
}

/// ユーザーと ID 連携を削除し、削除したユーザーを返す（最後の有効な admin は削除できない）
pub async fn delete_user(db: &dyn DatabaseAdapter, username: &str) -> Result<UserRecord> {
    let _admin_guard = ADMIN_CHANGE_LOCK.lock().await;
    let user = find_user(db, username).await?;
    ensure_other_admin(db, &user).await?;
    db.delete_user(&user).await?;
    db.delete_user_api_tokens(&user.username).await?;
    db.delete_user_oauth_refresh(&user.username).await?;
    Ok(user)
}

/// 既存のユーザーを外部 IdP のアカウント（Issuer + `sub`）に紐付ける。
/// `[auth.oidc].auto_create_users = false` の運用や、IdP と同名のローカルユーザーを使い続けるために使う
pub async fn link_identity(
    db: &dyn DatabaseAdapter,
    username: &str,
    provider: &str,
    subject: &str,
) -> Result<()> {
    find_user(db, username).await?;
    if let Some(linked) = db.get_identity_link(provider, subject).await? {
        return Err(AegisError::Validation(format!(
            "This {} account is already linked to user '{}'",
            provider, linked
        )));
    }
    db.insert_identity_link(provider, subject, username).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::password::verify_password;
    use aegis_db::SqliteAdapter;

    async fn memory_db() -> SqliteAdapter {
        let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
        adapter.init().await.unwrap();
        adapter
    }

    fn new_user(username: &str, role: &str) -> NewUser {
        NewUser {
            username: username.to_string(),
            password: "initial-pass".to_string(),
            role: role.to_string(),
            email: Some("".to_string()),
            display_name: Some("Editor One".to_string()),
        }
    }

    #[tokio::test]
    async fn test_user_lifecycle() {
        let db = memory_db().await;
        let created = create_user(&db, new_user(" editor1 ", "editor"))
            .await
            .unwrap();
        assert_eq!(created.username, "editor1");
        assert_eq!(created.email, None);
        assert_eq!(created.display_name.as_deref(), Some("Editor One"));
        assert!(!created.disabled);

        let duplicate = create_user(&db, new_user("editor1", "editor")).await;
        assert!(matches!(duplicate, Err(AegisError::Validation(_))));

        set_password(&db, "editor1", "changed-pass").await.unwrap();
        set_role(&db, "editor1", "admin").await.unwrap();
        set_disabled(&db, "editor1", true).await.unwrap();

        let stored = db.get_user_by_username("editor1").await.unwrap().unwrap();
        assert!(verify_password("changed-pass", &stored.password_hash).unwrap());
        assert_eq!(stored.role, "admin");
        assert!(stored.disabled);
        assert_eq!(stored.created_at, created.created_at);

        create_user(&db, new_user("admin", "admin")).await.unwrap();
        let usernames: Vec<String> = db
            .list_users()
            .await
            .unwrap()
            .into_iter()
            .map(|u| u.username)
            .collect();
        assert_eq!(usernames, ["admin", "editor1"]);
    }

    #[tokio::test]
    async fn test_update_and_delete_keep_an_admin() {
        let db = memory_db().await;
        create_user(&db, new_user("root", "admin")).await.unwrap();
        create_user(&db, new_user("editor1", "editor"))
            .await
            .unwrap();

        // The only admin can be neither demoted, disabled nor deleted
        let demote = UserChanges {
            role: Some("editor".to_string()),
            ..Default::default()
        };
        let disable = UserChanges {
            disabled: Some(true),
            ..Default::default()
        };
        assert!(update_user(&db, "root", demote.clone()).await.is_err());
        assert!(update_user(&db, "root", disable.clone()).await.is_err());
        assert!(delete_user(&db, "root").await.is_err());

        let updated = update_user(
            &db,
            "editor1",
            UserChanges {
                role: Some("admin".to_string()),
                email: Some(" editor@example.com ".to_string()),
                display_name: Some("  ".to_string()),
                password: Some("brand-new-pass".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.email.as_deref(), Some("editor@example.com"));
        assert_eq!(updated.display_name, None);
        assert!(verify_password("brand-new-pass", &updated.password_hash).unwrap());

        // With a second admin, the first one can step down
        update_user(&db, "root", demote).await.unwrap();
        assert!(update_user(&db, "editor1", disable).await.is_err());

        let (with_avatar, previous) = set_avatar(&db, "editor1", Some("avatars/a.png".to_string()))
            .await
            .unwrap();
        assert_eq!(with_avatar.avatar_key.as_deref(), Some("avatars/a.png"));
        assert_eq!(previous, None);
        let (_, previous) = set_avatar(&db, "editor1", None).await.unwrap();
        assert_eq!(previous.as_deref(), Some("avatars/a.png"));

        link_identity(&db, "root", "oidc", "https://idp#root")
            .await
            .unwrap();
        delete_user(&db, "root").await.unwrap();
        assert!(db.get_user_by_username("root").await.unwrap().is_none());
        assert_eq!(
            db.get_identity_link("oidc", "https://idp#root")
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn test_user_validation() {
        let db = memory_db().await;
        assert!(create_user(&db, new_user("root", "superuser"))
            .await
            .is_err());
        assert!(create_user(&db, new_user("has space", "editor"))
            .await
            .is_err());
        let mut short = new_user("shorty", "editor");
        short.password = "short".to_string();
        assert!(create_user(&db, short).await.is_err());
        assert!(matches!(
            set_role(&db, "nobody", "editor").await,
            Err(AegisError::NotFound(_))
        ));
        assert!(db.list_users().await.unwrap().is_empty());
    }

    /// メールアドレスは 1 人に 1 つ（大文字・小文字は区別しない）。作成でも更新でも、他人のものは使えない
    #[tokio::test]
    async fn test_an_email_address_belongs_to_one_user() {
        let db = memory_db().await;
        let with_email = |username: &str, email: &str| NewUser {
            email: Some(email.to_string()),
            ..new_user(username, "editor")
        };
        create_user(&db, with_email("alice", "alice@example.com"))
            .await
            .unwrap();
        let taken = create_user(&db, with_email("alice2", " Alice@Example.com "))
            .await
            .unwrap_err();
        assert!(matches!(taken, AegisError::Validation(ref m) if m == EMAIL_TAKEN_MESSAGE));

        create_user(&db, new_user("bob", "editor")).await.unwrap();
        let changed = update_user(
            &db,
            "bob",
            UserChanges {
                email: Some("ALICE@example.com".to_string()),
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(changed, Err(AegisError::Validation(_))));
        // 自分のメールアドレスのままの更新・大文字小文字の書き換えはできる
        update_user(
            &db,
            "alice",
            UserChanges {
                email: Some("Alice@example.com".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    /// 残り 2 人の admin を同時に降格しても、有効な admin が 0 人にはならない
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn test_concurrent_demotions_keep_one_admin() {
        let db = std::sync::Arc::new(memory_db().await);
        for name in ["root1", "root2"] {
            create_user(db.as_ref(), new_user(name, "admin"))
                .await
                .unwrap();
        }
        let mut tasks = tokio::task::JoinSet::new();
        for name in ["root1", "root2"] {
            let db = db.clone();
            tasks.spawn(async move {
                update_user(
                    db.as_ref(),
                    name,
                    UserChanges {
                        role: Some("editor".to_string()),
                        password: Some("a-new-password-1".to_string()),
                        ..Default::default()
                    },
                )
                .await
                .is_ok()
            });
        }
        let mut demoted = 0;
        while let Some(ok) = tasks.join_next().await {
            if ok.unwrap() {
                demoted += 1;
            }
        }
        assert_eq!(demoted, 1);
        let admins = db
            .list_users()
            .await
            .unwrap()
            .into_iter()
            .filter(|u| u.role == "admin" && !u.disabled)
            .count();
        assert_eq!(admins, 1);
    }
}
