#[cfg(test)]
mod tests {
    use crate::member::{
        MemberLoginRequest, MemberRegisterRequest, MemberService, MemberUpdateProfileRequest,
    };
    use aegis_audit::AuditService;
    use aegis_core::ShippingAddress;
    use aegis_db::{create_database_adapter, DatabaseAdapter, DatabaseConfig};
    use std::sync::Arc;

    async fn setup_service() -> (MemberService, Arc<dyn DatabaseAdapter>) {
        let config = DatabaseConfig {
            url: "sqlite::memory:".to_string(),
            ..DatabaseConfig::default()
        };
        let db = create_database_adapter(&config).await.unwrap();
        db.init().await.unwrap();

        let cache = Arc::new(aegis_cache::MemoryCacheBackend::new());
        let audit = Arc::new(AuditService::with_sinks(vec![]));

        let service = MemberService::new(db.clone(), cache, audit);
        (service, db)
    }

    /// 新規会員は最も低いレベルで始まり、管理者が設定にあるレベルへ変えられる（設定に無いレベルは断る）
    #[tokio::test]
    async fn test_member_level_starts_low_and_is_granted_by_an_admin() {
        let (service, _db) = setup_service().await;
        let service = service.with_levels(vec!["free".into(), "gold".into()]);
        let member = service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: "lv@example.com".to_string(),
                    password: "password123".to_string(),
                    name: "Member".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(member.level, "free");
        assert_eq!(service.get_profile(&member.id).await.unwrap().level, "free");

        let err = service.admin_set_level(&member.id, "paid", "admin-1").await;
        assert!(matches!(err, Err(aegis_core::AegisError::Validation(_))));
        let missing = service.admin_set_level("nobody", "gold", "admin-1").await;
        assert!(matches!(missing, Err(aegis_core::AegisError::NotFound(_))));

        service
            .admin_set_level(&member.id, "gold", "admin-1")
            .await
            .unwrap();
        assert_eq!(service.get_profile(&member.id).await.unwrap().level, "gold");
    }

    /// アバターのキーは、会員 ID の一覧からまとめて引ける（画像のある会員だけ。重複・空は問題ない）
    #[tokio::test]
    async fn test_avatar_keys_are_loaded_in_one_query() {
        let (service, _db) = setup_service().await;
        let mut ids = Vec::new();
        for email in ["a@example.com", "b@example.com", "c@example.com"] {
            let member = service
                .register(
                    MemberRegisterRequest {
                        locale: String::new(),
                        email: email.to_string(),
                        password: "password123".to_string(),
                        name: "Member".to_string(),
                        phone: None,
                        shipping_address: None,
                    },
                    None,
                    None,
                )
                .await
                .unwrap();
            ids.push(member.id);
        }
        assert!(service.avatar_keys(&[]).await.unwrap().is_empty());

        service
            .set_avatar(&ids[0], Some("avatars/a.png".to_string()))
            .await
            .unwrap();
        service
            .set_avatar(&ids[1], Some("avatars/b.png".to_string()))
            .await
            .unwrap();
        let mut asked = ids.clone();
        asked.push(ids[0].clone());
        asked.push("no-such-member".to_string());
        let keys = service.avatar_keys(&asked).await.unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[&ids[0]], "avatars/a.png");
        assert_eq!(keys[&ids[1]], "avatars/b.png");

        // 外した会員は入らない。返した前の値は呼び出し側が古い画像を消すのに使う
        let (_, previous) = service.set_avatar(&ids[0], None).await.unwrap();
        assert_eq!(previous.as_deref(), Some("avatars/a.png"));
        assert_eq!(service.avatar_keys(&ids).await.unwrap().len(), 1);
    }

    /// 公開名: 設定・変更・消去ができ、公開の場には公開名（なければ本名）が出る。長すぎる名前・改行は断る
    #[tokio::test]
    async fn test_nickname_is_the_public_name() {
        let (service, db) = setup_service().await;
        let member = service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: "nick@example.com".to_string(),
                    password: "password123".to_string(),
                    name: "Hanako Yamada".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await
            .unwrap();
        // 未設定: 本名が出る
        assert_eq!(member.nickname, None);
        assert_eq!(member.public_name(), "Hanako Yamada");

        let set = |nickname: &str| MemberUpdateProfileRequest {
            nickname: Some(nickname.to_string()),
            ..Default::default()
        };
        let updated = service
            .update_profile(&member.id, set("  hana  "))
            .await
            .unwrap();
        assert_eq!(updated.nickname.as_deref(), Some("hana"));
        assert_eq!(updated.public_name(), "hana");
        // 本名は変わらない
        assert_eq!(updated.name, "Hanako Yamada");
        assert_eq!(
            db.get_member_by_id(&member.id)
                .await
                .unwrap()
                .unwrap()
                .nickname
                .as_deref(),
            Some("hana")
        );

        // ほかの項目だけを更新しても、公開名は残る
        let renamed = service
            .update_profile(
                &member.id,
                MemberUpdateProfileRequest {
                    phone: Some("090-0000-0000".to_string()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(renamed.nickname.as_deref(), Some("hana"));

        // 長すぎる名前・制御文字は断る（変わらない）
        assert!(service
            .update_profile(&member.id, set(&"a".repeat(31)))
            .await
            .is_err());
        assert!(service
            .update_profile(
                &member.id,
                set("line
break")
            )
            .await
            .is_err());
        assert!(service
            .update_profile(&member.id, set(&"あ".repeat(30)))
            .await
            .is_ok());

        // 空にすると消える
        let cleared = service.update_profile(&member.id, set("  ")).await.unwrap();
        assert_eq!(cleared.nickname, None);
        assert_eq!(cleared.public_name(), "Hanako Yamada");
    }

    #[tokio::test]
    async fn test_member_registration_and_login() {
        let (service, _db) = setup_service().await;

        let reg_req = MemberRegisterRequest {
            locale: String::new(),
            email: "alice@example.com".to_string(),
            password: "password123".to_string(),
            name: "Alice Wonderland".to_string(),
            phone: Some("090-1234-5678".to_string()),
            shipping_address: Some(ShippingAddress {
                name: "Alice Wonderland".to_string(),
                postal_code: "100-0001".to_string(),
                region: "Tokyo".to_string(),
                city: "Chiyoda".to_string(),
                line1: "1-1".to_string(),
                line2: String::new(),
                phone: "090-1234-5678".to_string(),
                country: "JP".to_string(),
            }),
        };

        // 1. 登録
        let member = service
            .register(reg_req, Some("127.0.0.1".into()), None)
            .await
            .expect("Registration should succeed");

        assert_eq!(member.email, "alice@example.com");
        assert_eq!(member.name, "Alice Wonderland");
        assert_eq!(member.status, "active");

        // 重複登録の拒否
        let duplicate_res = service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: "ALICE@example.com".to_string(), // 大文字小文字同一視
                    password: "anotherpassword".to_string(),
                    name: "Alice Twin".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await;
        assert!(duplicate_res.is_err(), "Duplicate email should be rejected");

        // 2. ログイン
        let (session, profile) = service
            .login(
                MemberLoginRequest {
                    email: "alice@example.com".to_string(),
                    password: "password123".to_string(),
                },
                Some("127.0.0.1".into()),
                None,
            )
            .await
            .expect("Login should succeed");

        assert_eq!(profile.id, member.id);
        assert!(session.token.starts_with("mses_"));

        // 3. セッション検証
        let verified = service
            .verify_session(&session.token)
            .await
            .unwrap()
            .expect("Session should be valid");
        assert_eq!(verified.member_id, member.id);

        // 4. 不正パスワードでのログイン失敗
        let bad_login = service
            .login(
                MemberLoginRequest {
                    email: "alice@example.com".to_string(),
                    password: "wrongpassword".to_string(),
                },
                None,
                None,
            )
            .await;
        assert!(bad_login.is_err(), "Wrong password should fail");

        // 5. ログアウト
        service.logout(&session.token).await.unwrap();
        let expired = service.verify_session(&session.token).await.unwrap();
        assert!(
            expired.is_none(),
            "Session should be invalidated after logout"
        );
    }

    #[tokio::test]
    async fn test_profile_update_and_password_change() {
        let (service, _db) = setup_service().await;

        let member = service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: "bob@example.com".to_string(),
                    password: "oldpassword".to_string(),
                    name: "Bob".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await
            .unwrap();

        // プロフィール更新（名前とパスワード変更）
        let update_req = MemberUpdateProfileRequest {
            name: Some("Bob Builder".to_string()),
            nickname: None,
            phone: Some("080-9999-8888".to_string()),
            shipping_address: None,
            current_password: Some("oldpassword".to_string()),
            new_password: Some("newpassword123".to_string()),
        };

        let updated = service
            .update_profile(&member.id, update_req)
            .await
            .expect("Profile update should succeed");
        assert_eq!(updated.name, "Bob Builder");
        assert_eq!(updated.phone.as_deref(), Some("080-9999-8888"));

        // 旧パスワードでログイン失敗
        let failed_login = service
            .login(
                MemberLoginRequest {
                    email: "bob@example.com".to_string(),
                    password: "oldpassword".to_string(),
                },
                None,
                None,
            )
            .await;
        assert!(failed_login.is_err(), "Old password should not work");

        // 新パスワードでログイン成功
        let success_login = service
            .login(
                MemberLoginRequest {
                    email: "bob@example.com".to_string(),
                    password: "newpassword123".to_string(),
                },
                None,
                None,
            )
            .await;
        assert!(success_login.is_ok(), "New password should work");
    }

    #[tokio::test]
    async fn test_admin_member_management() {
        let (service, _db) = setup_service().await;

        let member = service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: "charlie@example.com".to_string(),
                    password: "password".to_string(),
                    name: "Charlie".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await
            .unwrap();

        // 管理者: 一覧取得
        let (list, total) = service.admin_list_members(10, 0).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(list[0].id, member.id);

        // 管理者: アカウント停止 (suspend)
        service
            .admin_set_status(&member.id, "suspended")
            .await
            .unwrap();

        let detail = service.admin_get_member(&member.id).await.unwrap();
        assert_eq!(detail.status, "suspended");

        // 停止中アカウントはログイン不可
        let login_res = service
            .login(
                MemberLoginRequest {
                    email: "charlie@example.com".to_string(),
                    password: "password".to_string(),
                },
                None,
                None,
            )
            .await;
        assert!(login_res.is_err(), "Suspended account cannot log in");
    }

    fn register_request(email: &str) -> MemberRegisterRequest {
        MemberRegisterRequest {
            locale: String::new(),
            email: email.to_string(),
            password: "password123".to_string(),
            name: "Bob".to_string(),
            phone: None,
            shipping_address: None,
        }
    }

    /// 新規の登録を止めても、登録済みの会員はログインできる
    #[tokio::test]
    async fn test_closed_registration_still_lets_existing_members_log_in() {
        let (open, db) = setup_service().await;
        open.register(register_request("bob@example.com"), None, None)
            .await
            .unwrap();

        let closed = MemberService::new(
            db.clone(),
            Arc::new(aegis_cache::MemoryCacheBackend::new()),
            Arc::new(AuditService::with_sinks(vec![])),
        )
        .with_registration_open(false);

        let refused = closed
            .register(register_request("carol@example.com"), None, None)
            .await
            .unwrap_err();
        assert!(
            matches!(refused, aegis_core::AegisError::PermissionDenied(_)),
            "{refused}"
        );
        assert!(db
            .get_member_by_email("carol@example.com")
            .await
            .unwrap()
            .is_none());

        let login = closed
            .login(
                MemberLoginRequest {
                    email: "bob@example.com".to_string(),
                    password: "password123".to_string(),
                },
                None,
                None,
            )
            .await;
        assert!(login.is_ok());
    }

    /// 設定から作る: 使わない設定なら作らない。日数はログインの有効期間になる
    #[tokio::test]
    async fn test_service_from_config() {
        use crate::config::{MemberRegistration, MembersConfig};
        let (_service, db) = setup_service().await;
        let build = |config: &MembersConfig| {
            MemberService::from_config(
                config,
                db.clone(),
                Arc::new(aegis_cache::MemoryCacheBackend::new()),
                Arc::new(AuditService::with_sinks(vec![])),
            )
        };

        let disabled = MembersConfig {
            enabled: false,
            ..MembersConfig::default()
        };
        assert!(build(&disabled).is_none());

        let service = build(&MembersConfig {
            enabled: true,
            registration: MemberRegistration::Closed,
            session_days: 2,
            ..MembersConfig::default()
        })
        .expect("enabled");
        assert!(service
            .register(register_request("dave@example.com"), None, None)
            .await
            .is_err());

        // 既定は無効（使うサイトだけが有効にする）。登録は開いていて、30 日
        let default = MembersConfig::default();
        assert!(!default.enabled);
        assert_eq!(default.registration, MemberRegistration::Open);
        assert_eq!(default.session_ttl_secs(), 30 * 24 * 3600);
    }

    async fn active_member(service: &MemberService, email: &str) -> String {
        service
            .register(
                MemberRegisterRequest {
                    locale: String::new(),
                    email: email.to_string(),
                    password: "password123".to_string(),
                    name: "Member".to_string(),
                    phone: None,
                    shipping_address: None,
                },
                None,
                None,
            )
            .await
            .unwrap()
            .id
    }

    /// 停止された会員は、自分でプロフィールを変えられず、停止も解けない（古い状態で書き戻さない）
    #[tokio::test]
    async fn test_a_suspended_member_cannot_update_the_profile() {
        let (service, db) = setup_service().await;
        let id = active_member(&service, "sus@example.com").await;
        service.admin_set_status(&id, "suspended").await.unwrap();

        let result = service
            .update_profile(
                &id,
                MemberUpdateProfileRequest {
                    name: Some("Renamed".to_string()),
                    ..Default::default()
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(aegis_core::AegisError::PermissionDenied(_))
        ));
        let stored = db.get_member_by_id(&id).await.unwrap().unwrap();
        assert_eq!(stored.status, "suspended");
        assert_eq!(stored.name, "Member");
    }

    /// プロフィールの更新は変えた列だけを書く（管理者が付けたランクを消さない）
    #[tokio::test]
    async fn test_a_profile_update_writes_only_the_changed_fields() {
        let (service, db) = setup_service().await;
        let service = service.with_levels(vec!["free".into(), "gold".into()]);
        let id = active_member(&service, "lv2@example.com").await;
        service
            .admin_set_level(&id, "gold", "admin-1")
            .await
            .unwrap();
        let updated = service
            .update_profile(
                &id,
                MemberUpdateProfileRequest {
                    nickname: Some("hana".to_string()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(updated.level, "gold");
        let stored = db.get_member_by_id(&id).await.unwrap().unwrap();
        assert_eq!(stored.level, "gold");
        assert_eq!(stored.nickname.as_deref(), Some("hana"));
    }

    /// ログインを始めた後（パスワードの検証中）に失効があれば、そのログインのセッションは使えない
    #[tokio::test]
    async fn test_a_session_issued_before_a_revocation_is_rejected() {
        let (service, db) = setup_service().await;
        let id = active_member(&service, "rev@example.com").await;
        let record = db.get_member_by_id(&id).await.unwrap().unwrap();

        let login_started = jiff::Timestamp::now();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        service.revoke_sessions(&id).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let late = service
            .create_session(&record, login_started)
            .await
            .unwrap();
        assert!(service.verify_session(&late.token).await.unwrap().is_none());

        let fresh = service
            .create_session(&record, jiff::Timestamp::now())
            .await
            .unwrap();
        assert!(service
            .verify_session(&fresh.token)
            .await
            .unwrap()
            .is_some());
    }
}
