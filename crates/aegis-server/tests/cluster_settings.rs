use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

use aegis_db::{DatabaseAdapter, SqliteAdapter};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

const ADMIN_PASSWORD: &str = "test-cluster-admin-password";

fn command(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aegis-server"));
    command
        .current_dir(dir)
        .args(["--config", "aegis.toml"])
        .kill_on_drop(true);
    command
}

async fn wait_for_status(http: &Client, url: &str, expected: StatusCode, deadline: Duration) {
    timeout(deadline, async {
        loop {
            if http
                .get(url)
                .send()
                .await
                .is_ok_and(|r| r.status() == expected)
            {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{url} did not return {expected} within {deadline:?}"));
}

async fn start_node(dir: &Path, http: &Client) -> (Child, String) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    drop(socket);
    let mut node = command(dir)
        .args(["run", "--host", "127.0.0.1", "--port", &port.to_string()])
        .spawn()
        .unwrap();
    let url = format!("http://127.0.0.1:{port}");
    wait_for_status(
        http,
        &format!("{url}/api/v1/health"),
        StatusCode::OK,
        Duration::from_secs(30),
    )
    .await;
    assert!(node.try_wait().unwrap().is_none());
    (node, url)
}

#[tokio::test]
#[ignore = "requires Docker Redis from task docker:dbs:up"]
async fn test_cluster_system_settings_e2e() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::write(
        dir.path().join("aegis.toml"),
        format!(
            r#"
[paths]
schemas_dir = {:?}
bundled_themes_dir = {:?}
[database]
url = "sqlite://cluster.db?mode=rwc"
[cache]
backend = "redis"
[runtime]
enable_wasm_plugins = false
[search]
enabled = false
"#,
            repo.join("schemas"),
            repo.join("themes"),
        ),
    )
    .unwrap();

    let init = command(dir.path())
        .args([
            "init",
            "--admin-user",
            "admin",
            "--admin-password",
            ADMIN_PASSWORD,
            "--non-interactive",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let http = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let (mut first, a) = start_node(dir.path(), &http).await;
    let (mut second, b) = start_node(dir.path(), &http).await;

    let session: Value = http
        .post(format!("{a}/api/v1/auth/session"))
        .json(&json!({"username": "admin", "password": ADMIN_PASSWORD}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = session["id"].as_str().expect("session token");
    let settings = http
        .put(format!("{a}/api/v1/system/settings"))
        .bearer_auth(token)
        .json(&json!({"maintenance_mode": true, "maintenance_message": "Cluster maintenance"}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        settings.status(),
        StatusCode::OK,
        "{}",
        settings.text().await.unwrap()
    );
    for url in [&a, &b] {
        wait_for_status(
            &http,
            url,
            StatusCode::SERVICE_UNAVAILABLE,
            Duration::from_secs(3),
        )
        .await;
        let response = http.get(url).send().await.unwrap();
        assert!(response
            .text()
            .await
            .unwrap()
            .contains("Cluster maintenance"));
    }

    // A committed change without a Pub/Sub message still reaches both nodes.
    let db = SqliteAdapter::connect(
        &format!(
            "sqlite://{}?mode=rw",
            dir.path().join("cluster.db").display()
        ),
        1,
    )
    .await
    .unwrap();
    db.apply_settings(&[
        ("system.maintenance_mode", None),
        ("system.maintenance_message", None),
    ])
    .await
    .unwrap();
    for url in [&a, &b] {
        wait_for_status(&http, url, StatusCode::OK, Duration::from_secs(12)).await;
    }

    first.kill().await.unwrap();
    second.kill().await.unwrap();
}
