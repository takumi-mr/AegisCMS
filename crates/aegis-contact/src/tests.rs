use jiff::Timestamp;
use std::sync::Mutex;

use aegis_cache::MemoryCacheBackend;
use aegis_core::{AuditActor, AuditEvent, AuditSink, NotificationEvent};
use aegis_db::SqliteAdapter;

use super::*;

#[derive(Default)]
struct RecordingNotifier(Mutex<Vec<NotificationEvent>>);

impl Notifier for RecordingNotifier {
    fn notify(&self, event: NotificationEvent) {
        self.0.lock().unwrap().push(event);
    }
}

impl RecordingNotifier {
    fn take(&self) -> Vec<NotificationEvent> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[derive(Default)]
struct RecordingSink(Mutex<Vec<AuditEvent>>);

#[async_trait::async_trait]
impl AuditSink for RecordingSink {
    fn name(&self) -> &str {
        "recording"
    }

    async fn record(&self, event: &AuditEvent) -> aegis_core::Result<()> {
        self.0.lock().unwrap().push(event.clone());
        Ok(())
    }
}

#[derive(Default)]
struct MemoryStorage(Mutex<std::collections::BTreeMap<String, Vec<u8>>>);

#[async_trait::async_trait]
impl StorageBackend for MemoryStorage {
    async fn put(
        &self,
        key: &str,
        data: &[u8],
        content_type: &str,
    ) -> aegis_core::Result<aegis_core::StorageMeta> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), data.to_vec());
        Ok(aegis_core::StorageMeta {
            key: key.to_string(),
            url: format!("/uploads/{}", key),
            size: data.len(),
            content_type: content_type.to_string(),
        })
    }

    async fn get(&self, key: &str) -> aegis_core::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or_else(|| AegisError::NotFound(key.to_string()))
    }

    async fn delete(&self, key: &str) -> aegis_core::Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }

    async fn list(
        &self,
        prefix: &str,
        _max_objects: usize,
    ) -> aegis_core::Result<Vec<aegis_core::StorageObject>> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .keys()
            .filter(|k| k.starts_with(prefix))
            .map(|k| aegis_core::StorageObject {
                key: k.clone(),
                url: String::new(),
                size: 0,
                content_type: String::new(),
                last_modified: None,
            })
            .collect())
    }

    fn public_url(&self, key: &str) -> String {
        format!("/uploads/{}", key)
    }
}

struct Fixture {
    storage: Arc<MemoryStorage>,
    service: ContactService,
    notifier: Arc<RecordingNotifier>,
    audit: Arc<RecordingSink>,
}

async fn fixture(configure: impl FnOnce(&mut ContactConfig)) -> Fixture {
    fixture_with(None, configure).await
}

async fn fixture_with(
    captcha: Option<aegis_captcha::CaptchaConfig>,
    configure: impl FnOnce(&mut ContactConfig),
) -> Fixture {
    let captcha = captcha.map(|c| Arc::new(aegis_captcha::Captcha::new(c, "[captcha]").unwrap()));
    let mut config = ContactConfig {
        enabled: true,
        ..ContactConfig::default()
    };
    configure(&mut config);
    let db = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    db.init().await.unwrap();
    let notifier = Arc::new(RecordingNotifier::default());
    let audit = Arc::new(RecordingSink::default());
    let storage = Arc::new(MemoryStorage::default());
    let service = ContactService::new(
        config,
        ContactDeps {
            db: Arc::new(db),
            cache: Arc::new(MemoryCacheBackend::new()),
            audit: Arc::new(AuditService::with_sinks(vec![audit.clone()])),
            storage: storage.clone(),
            notifier: Some(notifier.clone()),
            admin_url: "https://example.com/admin/".to_string(),
            captcha,
        },
    )
    .unwrap();
    Fixture {
        storage,
        service,
        notifier,
        audit,
    }
}

fn values(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn valid() -> HashMap<String, String> {
    values(&[
        ("name", "山田 花子"),
        ("email", "Hanako@Example.com"),
        ("subject", "導入の相談"),
        ("message", "見積もりをお願いします。"),
    ])
}

fn client(ip: &str) -> ClientInfo {
    ClientInfo {
        ip: Some(ip.to_string()),
        user_agent: Some("test".to_string()),
        locale: String::new(),
    }
}

fn admin() -> AuditOrigin {
    AuditOrigin {
        actor: Some(AuditActor {
            user_id: "admin".to_string(),
            role: "admin".to_string(),
        }),
        ..Default::default()
    }
}

#[tokio::test]
async fn test_submit_saves_and_notifies_staff() {
    let f = fixture(|_| {}).await;
    let saved = f
        .service
        .submit("default", &valid(), &client("203.0.113.1"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.status, "new");
    assert_eq!(saved.name, "山田 花子");
    assert_eq!(saved.email, "hanako@example.com");
    assert_eq!(saved.subject, "導入の相談");

    let notes = f.notifier.take();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].kind, "contact.received");
    assert!(matches!(notes[0].recipients[0], Recipient::Staff));
    assert_eq!(notes[0].data["form"]["title"], "Contact");
    assert_eq!(notes[0].data["message"]["subject"], "導入の相談");
    assert_eq!(
        notes[0].data["admin_url"],
        "https://example.com/admin/#contact"
    );
    // 空の項目は通知に入れない
    let labels: Vec<&str> = notes[0].data["message"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, vec!["Name", "Email", "Subject", "Message"]);

    let message = f.service.get(&saved.id).await.unwrap();
    assert_eq!(message.fields.len(), 4);
    assert_eq!(message.fields[3].value, "見積もりをお願いします。");
    assert_eq!(message.form_title, "Contact");
}

#[tokio::test]
async fn test_auto_reply_goes_to_the_sender() {
    let f = fixture(|config| {
        config.forms[0].auto_reply = true;
        config.notify_staff = false;
    })
    .await;
    f.service
        .submit("default", &valid(), &client("203.0.113.1"))
        .await
        .unwrap();
    let notes = f.notifier.take();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].kind, "contact.auto_reply");
    match &notes[0].recipients[0] {
        Recipient::Person { email, name } => {
            assert_eq!(email, "hanako@example.com");
            assert_eq!(name.as_deref(), Some("山田 花子"));
        }
        other => panic!("unexpected recipient {:?}", other),
    }
}

#[tokio::test]
async fn test_invalid_input_unknown_form_and_honeypot() {
    let f = fixture(|_| {}).await;
    let err = f
        .service
        .submit("default", &values(&[("name", "A")]), &client("203.0.113.1"))
        .await
        .unwrap_err();
    match err {
        ContactError::Invalid(errors) => {
            let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
            assert_eq!(fields, vec!["email", "message"]);
        }
        other => panic!("unexpected {:?}", other),
    }
    assert!(matches!(
        f.service
            .submit("missing", &valid(), &client("203.0.113.1"))
            .await,
        Err(ContactError::NotFound(_))
    ));

    let mut bot = valid();
    bot.insert("website".to_string(), "http://spam.example".to_string());
    assert!(f
        .service
        .submit("default", &bot, &client("203.0.113.1"))
        .await
        .unwrap()
        .is_none());
    let page = f
        .service
        .list(&AdminListQuery {
            limit: 10,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.total, 0);
    assert!(f.notifier.take().is_empty());
}

#[tokio::test]
async fn test_spam_is_saved_quietly_and_rate_limit() {
    let f = fixture(|config| {
        config.spam_words = vec!["casino".to_string()];
        config.max_per_ip_per_hour = 2;
    })
    .await;
    let mut spam = valid();
    spam.insert("message".to_string(), "Best CASINO online".to_string());
    let saved = f
        .service
        .submit("default", &spam, &client("203.0.113.1"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.status, "spam");
    assert!(f.notifier.take().is_empty());

    let mut links = valid();
    links.insert(
        "message".to_string(),
        "http://a.example http://b.example http://c.example www.d.example".to_string(),
    );
    let saved = f
        .service
        .submit("default", &links, &client("198.51.100.2"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.status, "spam");

    f.service
        .submit("default", &valid(), &client("203.0.113.1"))
        .await
        .unwrap();
    assert!(matches!(
        f.service
            .submit("default", &valid(), &client("203.0.113.1"))
            .await,
        Err(ContactError::RateLimited)
    ));
}

#[tokio::test]
async fn test_inbox_status_delete_and_audit() {
    let f = fixture(|_| {}).await;
    let mut ids = Vec::new();
    for ip in ["203.0.113.1", "203.0.113.2", "203.0.113.3"] {
        let saved = f
            .service
            .submit("default", &valid(), &client(ip))
            .await
            .unwrap()
            .unwrap();
        ids.push(saved.id);
    }
    assert_eq!(
        f.service
            .set_status(&admin(), &ids[..2], "done")
            .await
            .unwrap(),
        2
    );
    let page = f
        .service
        .list(&AdminListQuery {
            status: Some("new".to_string()),
            limit: 10,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.counts.get("done"), Some(&2));
    assert_eq!(page.counts.get("new"), Some(&1));

    assert!(matches!(
        f.service.set_status(&admin(), &ids, "archived").await,
        Err(ContactError::BadRequest(_))
    ));
    assert!(matches!(
        f.service.delete(&admin(), &[]).await,
        Err(ContactError::BadRequest(_))
    ));
    assert_eq!(
        f.service.delete(&admin(), &[ids[2].clone()]).await.unwrap(),
        1
    );
    assert!(matches!(
        f.service.get(&ids[2]).await,
        Err(ContactError::NotFound(_))
    ));

    let actions: Vec<String> = f
        .audit
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.action.as_str().to_string())
        .collect();
    assert_eq!(actions, vec!["contact.update", "contact.delete"]);
}

#[tokio::test]
async fn test_retention_deletes_old_messages() {
    let f = fixture(|config| config.retention_days = 30).await;
    f.service
        .submit("default", &valid(), &client("203.0.113.1"))
        .await
        .unwrap();
    assert_eq!(f.service.apply_retention(Timestamp::now()).await, 0);
    assert_eq!(
        f.service
            .apply_retention(Timestamp::now() + aegis_core::time::days(31))
            .await,
        1
    );
}

#[test]
fn test_forms_summary_and_default_form() {
    let config = ContactConfig {
        forms: vec![
            FormConfig {
                name: "sales".into(),
                subject_field: "topic".into(),
                fields: vec![FieldConfig {
                    name: "topic".into(),
                    label: "Topic".into(),
                    kind: FieldKind::Text,
                    required: true,
                    placeholder: String::new(),
                    options: vec![],
                    max_length: None,
                }],
                ..FormConfig::default()
            },
            FormConfig::default(),
        ],
        ..ContactConfig::default()
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    let f = rt.block_on(fixture(|c| {
        *c = ContactConfig {
            enabled: true,
            ..config
        }
    }));
    assert_eq!(f.service.default_form().name, "default");
    let forms = f.service.forms();
    assert_eq!(forms[0].path, "/contact/sales");
    assert_eq!(forms[0].title, "Contact");

    // subject_field の値が件名になる
    let saved = rt
        .block_on(f.service.submit(
            "sales",
            &values(&[("topic", "Pricing")]),
            &client("203.0.113.9"),
        ))
        .unwrap()
        .unwrap();
    assert_eq!(saved.subject, "Pricing");
    assert_eq!(saved.email, "");
}

fn attach_form(config: &mut ContactConfig) {
    let mut form = FormConfig {
        fields: config::default_fields("en"),
        ..FormConfig::default()
    };
    form.fields.push(FieldConfig {
        name: "attachment".to_string(),
        label: "Attachment".to_string(),
        kind: FieldKind::File,
        required: false,
        placeholder: String::new(),
        options: Vec::new(),
        max_length: None,
    });
    config.forms = vec![form];
}

fn upload(filename: &str, data: &[u8]) -> UploadedFile {
    UploadedFile {
        field: "attachment".to_string(),
        filename: filename.to_string(),
        data: data.to_vec(),
    }
}

#[tokio::test]
async fn test_attachment_is_stored_downloaded_and_deleted() {
    let f = fixture(attach_form).await;
    let saved = f
        .service
        .submit_with_files(
            "default",
            &valid(),
            &[upload("../見積もり 2026.PDF", b"%PDF-1.4")],
            &client("203.0.113.1"),
        )
        .await
        .unwrap()
        .unwrap();
    let message = f.service.get(&saved.id).await.unwrap();
    let file = message
        .fields
        .iter()
        .find(|v| v.name == "attachment")
        .unwrap();
    assert_eq!(file.value, "見積もり 2026.PDF");
    let attachment = file.file.clone().unwrap();
    assert!(attachment
        .key
        .starts_with(&format!("contact/{}/", saved.id)));
    assert!(attachment.key.ends_with(".pdf"));
    assert_eq!(attachment.size, 8);
    assert_eq!(attachment.content_type, "application/pdf");
    assert_eq!(f.storage.0.lock().unwrap().len(), 1);

    let (meta, data) = f.service.attachment(&saved.id, "attachment").await.unwrap();
    assert_eq!(meta.filename, "見積もり 2026.PDF");
    assert_eq!(data, b"%PDF-1.4");
    assert!(matches!(
        f.service.attachment(&saved.id, "message").await,
        Err(ContactError::NotFound(_))
    ));

    f.service
        .delete(&admin(), std::slice::from_ref(&saved.id))
        .await
        .unwrap();
    assert!(f.storage.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn test_attachment_rules() {
    let f = fixture(|c| {
        attach_form(c);
        c.max_attachment_mb = 1;
    })
    .await;
    let submit = |file: UploadedFile| {
        let f = &f;
        async move {
            f.service
                .submit_with_files("default", &valid(), &[file], &client("203.0.113.2"))
                .await
        }
    };
    let code = |result: ContactResult<Option<ContactMessageRecord>>| match result {
        Err(ContactError::Invalid(errors)) => errors[0].code.clone(),
        other => panic!("expected an input error, got {:?}", other.map(|_| ())),
    };
    assert_eq!(
        code(submit(upload("run.exe", b"MZ")).await),
        "invalid_file_type"
    );
    assert_eq!(
        code(submit(upload("noext", b"x")).await),
        "invalid_file_type"
    );
    assert_eq!(
        code(submit(upload("big.png", &vec![0u8; 1024 * 1024 + 1])).await),
        "file_too_large"
    );
    assert!(f.storage.0.lock().unwrap().is_empty());
    // ファイルを選ばずに送る（空のファイル名・空の中身）のは、任意の項目なら誤りではない
    let none = submit(upload("", b"")).await.unwrap().unwrap();
    assert!(f.service.get(&none.id).await.unwrap().fields[4]
        .file
        .is_none());
}

#[tokio::test]
async fn test_required_attachment() {
    let f = fixture(|c| {
        attach_form(c);
        c.forms[0].fields[4].required = true;
    })
    .await;
    let result = f
        .service
        .submit("default", &valid(), &client("203.0.113.3"))
        .await;
    match result {
        Err(ContactError::Invalid(errors)) => assert_eq!(errors[0].code, "required"),
        other => panic!("expected required, got {:?}", other.map(|_| ())),
    }
}

#[tokio::test]
async fn test_retention_removes_attachments() {
    let f = fixture(|c| {
        attach_form(c);
        c.retention_days = 30;
    })
    .await;
    f.service
        .submit_with_files(
            "default",
            &valid(),
            &[upload("a.txt", b"hello")],
            &client("203.0.113.4"),
        )
        .await
        .unwrap();
    assert_eq!(f.storage.0.lock().unwrap().len(), 1);
    assert_eq!(f.service.apply_retention(Timestamp::now()).await, 0);
    let later = Timestamp::now() + aegis_core::time::days(31);
    assert_eq!(f.service.apply_retention(later).await, 1);
    assert!(f.storage.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn test_full_text_search() {
    let f = fixture(attach_form).await;
    let send = |ip: &'static str, pairs: &[(&str, &str)], file: Option<UploadedFile>| {
        let mut input = valid();
        input.extend(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let f = &f;
        async move {
            let files: Vec<UploadedFile> = file.into_iter().collect();
            f.service
                .submit_with_files("default", &input, &files, &client(ip))
                .await
                .unwrap()
                .unwrap()
        }
    };
    send(
        "203.0.113.10",
        &[("message", "Pricing for ACME Corp")],
        None,
    )
    .await;
    send(
        "203.0.113.11",
        &[
            ("name", "Taro"),
            ("email", "taro@example.org"),
            ("message", "Hello"),
        ],
        Some(upload("contract-draft.pdf", b"%PDF")),
    )
    .await;
    send(
        "203.0.113.12",
        &[("subject", "名前のテスト"), ("message", "別件")],
        None,
    )
    .await;

    let search = |q: &str| {
        let q = q.to_string();
        let f = &f;
        async move {
            f.service
                .list(&AdminListQuery {
                    q: Some(q),
                    limit: 50,
                    ..Default::default()
                })
                .await
                .unwrap()
        }
    };
    assert_eq!(search("acme").await.total, 1);
    assert_eq!(search("ACME pricing").await.total, 1);
    assert_eq!(search("acme taro").await.total, 0);
    assert_eq!(search("example.org").await.total, 1);
    assert_eq!(search("contract-draft").await.total, 1);
    assert_eq!(search("テスト").await.total, 1);
    // JSON の項目名（name / label / value）には当たらない
    assert_eq!(search("label").await.total, 0);
    assert_eq!(search("   ").await.total, 3);
    let page = f
        .service
        .list(&AdminListQuery {
            q: Some("a".to_string()),
            limit: 1,
            offset: 1,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 1);
    assert!(page.total >= 2);
}

/// 手元で動く siteverify（トークン `good` だけ通す。`down` は 500）。呼ばれた回数も返す
async fn mock_captcha_service() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = axum::Router::new().route(
        "/siteverify",
        axum::routing::post(
            move |axum::Form(form): axum::Form<HashMap<String, String>>| {
                counter.fetch_add(1, Ordering::SeqCst);
                async move {
                    match form.get("response").map(String::as_str) {
                        Some("good") => (axum::http::StatusCode::OK, r#"{"success": true}"#),
                        Some("down") => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "down"),
                        _ => (axum::http::StatusCode::OK, r#"{"success": false}"#),
                    }
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/siteverify", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, calls)
}

fn captcha_config(verify_url: &str, fail_open: bool) -> aegis_captcha::CaptchaConfig {
    aegis_captcha::CaptchaConfig {
        provider: aegis_captcha::Provider::Turnstile,
        site_key: "site-key".to_string(),
        secret: "secret-key".to_string(),
        fail_open,
        timeout_secs: 5,
        verify_url: verify_url.to_string(),
        script_url: String::new(),
        widget_class: String::new(),
        response_field: String::new(),
    }
}

fn with_token(token: &str) -> HashMap<String, String> {
    let mut v = valid();
    v.insert("cf-turnstile-response".to_string(), token.to_string());
    v
}

#[tokio::test]
async fn test_captcha_is_off_unless_configured() {
    let f = fixture(|_| {}).await;
    assert_eq!(f.service.captcha_widget_html(), "");
    assert!(f.service.captcha_csp_hosts().is_empty());
    let form = f.service.default_form();
    let html = f
        .service
        .form_html(form, "/contact/default", &HashMap::new(), &[]);
    assert!(!html.contains("aegis-contact-captcha"));
    f.service
        .submit("default", &valid(), &client("203.0.113.1"))
        .await
        .unwrap();
}

#[tokio::test]
async fn test_captcha_gates_the_submission() {
    let (url, calls) = mock_captcha_service().await;
    let f = fixture_with(Some(captcha_config(&url, false)), |c| {
        c.max_per_ip_per_hour = 1;
    })
    .await;
    let ip = client("203.0.113.1");

    // ウィジェットは送信ボタンの前に入る
    let form = f.service.default_form();
    let html = f
        .service
        .form_html(form, "/contact/default", &HashMap::new(), &[]);
    let widget = html.find("class=\"cf-turnstile\"").expect("widget");
    assert!(widget < html.find("<button").unwrap());
    assert!(html.contains("data-sitekey=\"site-key\""));
    assert_eq!(f.service.captcha_csp_hosts(), ["challenges.cloudflare.com"]);

    // トークンが無い・違うものは保存せず、IP の枠も使わない
    for values in [valid(), with_token("wrong")] {
        let err = f.service.submit("default", &values, &ip).await.unwrap_err();
        assert!(
            matches!(err, ContactError::Captcha(CaptchaError::Failed)),
            "{err}"
        );
    }
    assert_eq!(
        f.service
            .list(&AdminListQuery::default())
            .await
            .unwrap()
            .total,
        0
    );

    // 通ったら保存する（トークンの欄は項目として保存しない）。枠は 1 回分
    let saved = f
        .service
        .submit("default", &with_token("good"), &ip)
        .await
        .unwrap()
        .unwrap();
    assert!(!saved.fields_json.contains("turnstile"));
    assert!(matches!(
        f.service.submit("default", &with_token("good"), &ip).await,
        Err(ContactError::RateLimited)
    ));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[tokio::test]
async fn test_captcha_is_not_asked_for_bots_or_invalid_input() {
    let (url, calls) = mock_captcha_service().await;
    let f = fixture_with(Some(captcha_config(&url, false)), |_| {}).await;
    let mut bot = with_token("good");
    bot.insert("website".to_string(), "http://spam.example".to_string());
    assert!(f
        .service
        .submit("default", &bot, &client("203.0.113.1"))
        .await
        .unwrap()
        .is_none());
    let mut invalid = with_token("good");
    invalid.remove("email");
    assert!(matches!(
        f.service
            .submit("default", &invalid, &client("203.0.113.1"))
            .await,
        Err(ContactError::Invalid(_))
    ));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn test_captcha_service_down_fails_closed_unless_fail_open() {
    let (url, _) = mock_captcha_service().await;
    let closed = fixture_with(Some(captcha_config(&url, false)), |_| {}).await;
    assert!(matches!(
        closed
            .service
            .submit("default", &with_token("down"), &client("203.0.113.1"))
            .await,
        Err(ContactError::Captcha(CaptchaError::Unavailable))
    ));
    assert_eq!(
        closed
            .service
            .list(&AdminListQuery::default())
            .await
            .unwrap()
            .total,
        0
    );

    let open = fixture_with(Some(captcha_config(&url, true)), |_| {}).await;
    open.service
        .submit("default", &with_token("down"), &client("203.0.113.1"))
        .await
        .unwrap();
    // 検証サービスが「違う」と答えたものは、fail_open でも通さない
    assert!(matches!(
        open.service
            .submit("default", &with_token("wrong"), &client("203.0.113.1"))
            .await,
        Err(ContactError::Captcha(CaptchaError::Failed))
    ));
}

/// 送信したページの言語で、組み込みの項目名・入力の誤り・自動返信を出す。受信箱と運営者への通知は
/// サイトの言語のまま
#[tokio::test]
async fn test_a_submission_from_another_language_gets_that_language() {
    let f = fixture(|c| {
        c.locale = "ja".into();
        c.forms[0].auto_reply = true;
    })
    .await;
    let japanese = &f.service.form("default").unwrap().fields[0].label;
    let english = &f.service.form_in("en", "default").unwrap().fields[0].label;
    assert_ne!(japanese, english);
    assert_eq!(
        &f.service.form_in("fr", "default").unwrap().fields[0].label,
        japanese
    );

    let visitor = ClientInfo {
        locale: "en".to_string(),
        ..client("203.0.113.1")
    };
    let Err(ContactError::Invalid(errors)) =
        f.service.submit("default", &values(&[]), &visitor).await
    else {
        panic!("an empty form is invalid");
    };
    assert!(errors[0].message.contains(english), "{:?}", errors[0]);

    let saved = f
        .service
        .submit("default", &valid(), &visitor)
        .await
        .unwrap()
        .unwrap();
    assert!(saved.fields_json.contains(japanese));

    let notes = f.notifier.take();
    let staff = notes.iter().find(|n| n.kind == "contact.received").unwrap();
    assert_eq!(staff.locale, None);
    assert_eq!(&staff.data["message"]["fields"][0]["label"], japanese);
    let reply = notes
        .iter()
        .find(|n| n.kind == "contact.auto_reply")
        .unwrap();
    assert_eq!(reply.locale.as_deref(), Some("en"));
    assert_eq!(&reply.data["message"]["fields"][0]["label"], english);
    assert_eq!(
        reply.data["form"]["title"],
        f.service.form_in("en", "default").unwrap().title
    );
}

/// 設定に書いた文言は、どの言語のページでも書いたとおりに出す
#[tokio::test]
async fn test_configured_text_is_not_replaced_by_the_page_language() {
    let f = fixture(|c| c.forms[0].title = "ご相談窓口".into()).await;
    assert_eq!(
        f.service.form_in("en", "default").unwrap().title,
        "ご相談窓口"
    );
}
