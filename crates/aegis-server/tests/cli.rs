//! `aegis-server` の CLI を、実際のバイナリで動かして確かめる。
//! 各テストは使い捨てのディレクトリに SQLite の DB を作るので、外部のサービスは要らない。

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const ADMIN_PASSWORD: &str = "cli-test-admin-password";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 設定ファイルと DB を持つ、使い捨てのサイト
struct Site {
    dir: tempfile::TempDir,
}

impl Site {
    fn new(extra_config: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = format!(
            r#"
[paths]
schemas_dir = {:?}
bundled_themes_dir = {:?}
plugins_dir = "plugins"
[database]
url = "sqlite://site.db?mode=rwc"
[search]
enabled = false
{extra_config}
"#,
            repo().join("schemas"),
            repo().join("themes"),
        );
        std::fs::write(dir.path().join("aegis.toml"), config).unwrap();
        Self { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aegis-server"));
        command
            .current_dir(self.path())
            .args(["--config", "aegis.toml"])
            .args(args)
            .env("RUST_LOG", "warn")
            .env_remove("AEGIS_USER_PASSWORD")
            .env_remove("AEGIS_ADMIN_PASSWORD")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// 成功することを確かめて、標準出力を返す
    fn ok(&self, args: &[&str]) -> String {
        succeeded(args, self.run(args))
    }

    /// 失敗することを確かめて、標準エラー出力を返す
    fn fails(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(!output.status.success(), "{args:?} should fail");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn with_password(&self, args: &[&str], password: &str) -> String {
        let output = self
            .command(args)
            .env("AEGIS_USER_PASSWORD", password)
            .output()
            .unwrap();
        succeeded(args, output)
    }

    fn init(&self) -> String {
        self.ok(&[
            "init",
            "--non-interactive",
            "--site-title",
            "CLI Site",
            "--admin-password",
            ADMIN_PASSWORD,
        ])
    }
}

fn succeeded(args: &[&str], output: Output) -> String {
    assert!(
        output.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn init_creates_the_admin_and_sample_content() {
    let site = Site::new("");
    let output = site.init();
    assert!(output.contains("CLI Site"), "{output}");
    assert!(output.contains("Admin User : admin"), "{output}");
    assert!(output.contains("welcome-to-aegiscms"), "{output}");

    let users = site.ok(&["user", "list"]);
    assert!(users.contains("admin"), "{users}");
    assert!(users.contains("active"), "{users}");
}

#[test]
fn init_without_a_password_fails_when_not_interactive() {
    let site = Site::new("");
    let error = site.fails(&["init", "--non-interactive"]);
    assert!(error.contains("Admin password is required"), "{error}");
}

#[test]
fn init_can_skip_the_sample_content() {
    let site = Site::new("");
    let output = site.ok(&[
        "init",
        "--non-interactive",
        "--admin-password",
        ADMIN_PASSWORD,
        "--sample-data",
        "false",
    ]);
    assert!(!output.contains("welcome-to-aegiscms"), "{output}");
}

#[test]
fn user_commands_change_the_account() {
    let site = Site::new("");
    assert!(site.ok(&["migrate"]).is_empty());
    assert!(site.ok(&["user", "list"]).contains("No users"));

    let added = site.with_password(
        &[
            "user",
            "add",
            "writer",
            "--role",
            "contributor",
            "--email",
            "writer@example.com",
        ],
        "first-writer-password",
    );
    assert!(added.contains("Created user 'writer' (role: contributor)"));
    // 最後の管理者は無効にできないので、管理者も 1 人作る
    site.with_password(
        &["user", "add", "root", "--role", "admin"],
        "root-user-password",
    );

    site.with_password(&["user", "passwd", "writer"], "second-writer-password");
    assert!(site
        .ok(&["user", "role", "writer", "editor"])
        .contains("to editor"));
    site.ok(&["user", "disable", "writer"]);
    let listed = site.ok(&["user", "list"]);
    let writer = listed.lines().find(|l| l.starts_with("writer")).unwrap();
    assert!(writer.contains("editor"), "{writer}");
    assert!(writer.contains("disabled"), "{writer}");
    assert!(writer.contains("writer@example.com"), "{writer}");

    site.ok(&["user", "enable", "writer"]);
    assert!(!site.ok(&["user", "list"]).contains("disabled"));
    assert!(site
        .ok(&["user", "disable2fa", "writer"])
        .contains("Disabled two-factor authentication"));
}

#[test]
fn api_tokens_are_issued_listed_and_revoked() {
    let site = Site::new("");
    site.init();

    let created = site.ok(&[
        "user",
        "token-create",
        "admin",
        "--name",
        "deploy-bot",
        "--role",
        "editor",
        "--no-expiry",
    ]);
    assert!(created.contains("expires: never"), "{created}");
    let token = created.lines().last().unwrap().trim();

    let listed = site.ok(&["user", "token-list", "admin"]);
    assert!(listed.contains("deploy-bot"), "{listed}");
    assert!(!listed.contains(token), "the token must not be shown again");
    let id = listed.split_whitespace().next().unwrap();

    // 他のユーザー名では取り消せない
    let error = site.fails(&["user", "token-revoke", "someone-else", id]);
    assert!(error.contains("No API token"), "{error}");
    site.ok(&["user", "token-revoke", "admin", id]);
    assert!(site.ok(&["user", "token-list", "admin"]).trim().is_empty());
}

#[test]
fn external_accounts_are_linked_only_when_the_provider_is_configured() {
    let unconfigured = Site::new("");
    unconfigured.init();
    let error = unconfigured.fails(&["user", "link-oidc", "admin", "subject-1"]);
    assert!(error.contains("issuer_url is not set"), "{error}");
    let error = unconfigured.fails(&["user", "link-saml", "admin", "name-1"]);
    assert!(error.contains("idp_entity_id is not set"), "{error}");

    let configured = Site::new(
        r#"
[auth.oidc]
issuer_url = "https://idp.example.com"
[auth.saml]
idp_entity_id = "https://saml.example.com/metadata"
"#,
    );
    configured.init();
    let linked = configured.ok(&["user", "link-oidc", "admin", "subject-1"]);
    assert!(
        linked.contains("Linked 'admin' to OIDC subject"),
        "{linked}"
    );
    let linked = configured.ok(&["user", "link-saml", "admin", "name-1"]);
    assert!(
        linked.contains("Linked 'admin' to SAML subject"),
        "{linked}"
    );
}

#[test]
fn login_lockouts_cannot_be_cleared_through_the_memory_cache() {
    let site = Site::new("");
    site.init();
    let error = site.fails(&["user", "unlock", "admin"]);
    assert!(error.contains("cannot reach them"), "{error}");
    let error = site.fails(&["user", "unlock-ip", "not-an-address"]);
    assert!(error.contains("is not an IP address"), "{error}");
    let error = site.fails(&["user", "unlock-ip", "192.0.2.1"]);
    assert!(error.contains("cannot reach them"), "{error}");
}

#[test]
fn codegen_writes_types_and_openapi() {
    let site = Site::new("");
    let types = site.ok(&["codegen", "--target", "ts"]);
    assert!(types.contains("interface"), "{types}");

    site.ok(&[
        "codegen",
        "--target",
        "openapi",
        "--output",
        "out/openapi.json",
    ]);
    let spec = std::fs::read_to_string(site.path().join("out/openapi.json")).unwrap();
    let spec: serde_json::Value = serde_json::from_str(&spec).unwrap();
    assert!(spec.get("openapi").is_some());

    let error = site.fails(&["codegen", "--target", "cobol"]);
    assert!(error.contains("Unknown codegen target"), "{error}");
}

#[test]
fn migrate_prepares_a_separate_forum_database() {
    let site = Site::new(
        r#"
[forum]
enabled = true
database_url = "sqlite://forum.db?mode=rwc"
"#,
    );
    site.ok(&["migrate"]);
    assert!(site.path().join("site.db").is_file());
    assert!(site.path().join("forum.db").is_file());
}

#[test]
fn listing_plugins_reports_an_empty_directory_and_broken_plugins() {
    let site = Site::new("");
    assert!(site
        .ok(&["plugin", "list"])
        .contains("No plugins installed"));

    let broken = site.path().join("plugins/broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("plugin.toml"), "this is not a manifest").unwrap();
    let listed = site.ok(&["plugin", "list"]);
    let line = listed.lines().find(|l| l.starts_with("broken")).unwrap();
    assert!(line.contains("disabled"), "{line}");
    assert!(line.contains('!'), "the problem is shown: {line}");
}

#[test]
fn forgetting_a_package_that_is_not_shared_fails() {
    let site = Site::new("");
    site.ok(&["migrate"]);
    let error = site.fails(&["package", "forget", "theme", "missing"]);
    assert!(error.contains("No shared theme named 'missing'"), "{error}");
}

#[test]
fn notify_test_explains_why_nothing_is_sent() {
    let disabled = Site::new("");
    let error = disabled.fails(&["notify", "test", "--staff"]);
    assert!(error.contains("Notifications are disabled"), "{error}");

    // "test" を送らない設定なら、どこにも届かない
    let silenced = Site::new(
        "[notifications]
enabled = true
channels = [\"log\"]
disabled_events = [\"test\"]
",
    );
    let error = silenced.fails(&["notify", "test", "--to", "someone@example.com"]);
    assert!(error.contains("Nothing was sent"), "{error}");

    let logging = Site::new(
        "[notifications]
enabled = true
channels = [\"log\"]
",
    );
    let sent = logging.ok(&["notify", "test", "--to", "someone@example.com"]);
    assert!(sent.contains("log: sent"), "{sent}");
}

#[test]
fn a_backup_restores_into_another_site() {
    let source = Site::new("");
    source.init();
    let archive = source.path().join("backup.zip");
    let archive = archive.to_str().unwrap();

    let dumped = source.ok(&["dump", "--output", archive]);
    assert!(dumped.contains("Backup created"), "{dumped}");

    let target = Site::new("");
    let verified = target.ok(&["restore", "--input", archive, "--verify-only"]);
    assert!(verified.contains("Verified backup"), "{verified}");

    target.ok(&["migrate"]);
    let restored = target.ok(&["restore", "--input", archive, "--overwrite"]);
    assert!(restored.contains("Restored from"), "{restored}");
    assert!(target.ok(&["user", "list"]).contains("admin"));

    let error = target.fails(&["dump", "--output", "x.zip", "--no-database", "--no-storage"]);
    assert!(error.contains("Nothing to dump"), "{error}");
    let error = target.fails(&[
        "restore",
        "--input",
        archive,
        "--no-database",
        "--no-storage",
    ]);
    assert!(error.contains("Nothing to restore"), "{error}");
}

#[test]
fn a_wordpress_theme_is_converted() {
    let site = Site::new("");
    let source = site.path().join("wp-theme");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("style.css"),
        "/*\nTheme Name: Cli Sample\nVersion: 1.0\n*/\nbody { color: red; }\n",
    )
    .unwrap();
    let starter = repo().join("themes/wordpress-classic");

    let output = site.ok(&[
        "theme",
        "import-wordpress",
        source.to_str().unwrap(),
        "--themes-dir",
        "converted",
        "--starter",
        starter.to_str().unwrap(),
    ]);
    assert!(output.contains("Created theme 'wp-theme'"), "{output}");
    assert!(site.path().join("converted/wp-theme/theme.json").is_file());
}

#[test]
fn deploy_files_are_generated_from_the_site_list() {
    let site = Site::new("");
    let deploy = site.path().join("deploy");
    std::fs::create_dir_all(&deploy).unwrap();
    std::fs::copy(
        repo().join("deploy/caddy/sites.example.toml"),
        deploy.join("sites.toml"),
    )
    .unwrap();

    let output = site.ok(&[
        "deploy",
        "generate",
        "--dir",
        deploy.to_str().unwrap(),
        "--builtin",
        repo().to_str().unwrap(),
    ]);
    assert!(output.contains("generated"), "{output}");
    assert!(deploy.join("compose.yaml").is_file());
    assert!(deploy.join("Caddyfile").is_file());
}
