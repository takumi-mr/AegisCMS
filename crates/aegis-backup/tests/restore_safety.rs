//! 復元が拒否する条件: 壊れた・書き換えられたアーカイブと、上書きを指定しないときの衝突

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use aegis_backup::{
    dump_to_file, restore_from_file, verify_backup_file, DumpOptions, RestoreOptions,
};
use aegis_core::StorageBackend;
use aegis_db::{DatabaseAdapter, DatabaseConfig};
use aegis_storage::LocalStorageBackend;
use serde_json::Value;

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

fn storage(dir: &Path) -> Arc<dyn StorageBackend> {
    Arc::new(LocalStorageBackend::new(dir, "/uploads".to_string()))
}

/// 設定 1 件とファイル 1 件を持つサイトのバックアップ
async fn backup(dir: &Path) -> Vec<u8> {
    let db = database().await;
    db.set_setting("site.title", "Original").await.unwrap();
    let files = storage(&dir.join("source"));
    files
        .put("images/a.txt", b"file body", "text/plain")
        .await
        .unwrap();
    let archive = dir.join("backup.zip");
    dump_to_file(
        &db,
        &files,
        &HashMap::new(),
        &DumpOptions::default(),
        &archive,
    )
    .await
    .unwrap();
    std::fs::read(archive).unwrap()
}

/// ZIP の中の 1 つのファイルを書き換える
fn rewrite(archive: &[u8], name: &str, change: impl Fn(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut source = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut found = false;
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if entry_name == name {
            content = change(content);
            found = true;
        }
        writer.start_file(entry_name, options).unwrap();
        writer.write_all(&content).unwrap();
    }
    assert!(found, "{name} is not in the archive");
    writer.finish().unwrap().into_inner()
}

fn rewrite_manifest(archive: &[u8], change: impl Fn(&mut Value)) -> Vec<u8> {
    rewrite(archive, "manifest.json", |bytes| {
        let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
        change(&mut manifest);
        serde_json::to_vec(&manifest).unwrap()
    })
}

#[tokio::test]
async fn damaged_and_altered_archives_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let good = backup(dir.path()).await;
    let path = dir.path().join("case.zip");
    std::fs::write(&path, &good).unwrap();
    let manifest = verify_backup_file(&path).unwrap();
    let file = manifest.storage.files[0].path.clone();

    let cases = [
        (
            rewrite_manifest(&good, |m| m["format_version"] = 999.into()),
            "Unsupported backup format_version",
        ),
        (
            rewrite(&good, "manifest.json", |_| b"{".to_vec()),
            "Invalid manifest.json",
        ),
        (
            rewrite(&good, "database/settings.json", |_| b"{}".to_vec()),
            "Checksum mismatch",
        ),
        (
            rewrite(&good, &file, |_| b"FILE BODY".to_vec()),
            "Checksum mismatch",
        ),
        (
            rewrite(&good, &file, |_| b"short".to_vec()),
            "Size mismatch",
        ),
        (
            rewrite_manifest(&good, |m| {
                m["storage"]["files"][0]["key"] = "../outside.txt".into()
            }),
            "Unsafe path in storage manifest",
        ),
        (
            rewrite_manifest(&good, |m| {
                m["database"]["tables"][0]["path"] = "../outside.json".into()
            }),
            "Unsafe path in database manifest",
        ),
    ];

    for (archive, expected) in cases {
        std::fs::write(&path, archive).unwrap();
        let error = verify_backup_file(&path).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}: {error}");

        let db = database().await;
        let files = storage(&dir.path().join("target"));
        let restored = restore_from_file(
            &db,
            &files,
            &HashMap::new(),
            &RestoreOptions {
                include_database: true,
                include_storage: true,
                overwrite: true,
            },
            &path,
        )
        .await;
        assert!(restored.is_err(), "{expected}");
        assert!(db.list_settings().await.unwrap().is_empty(), "{expected}");
    }
    assert!(!dir.path().join("outside.txt").exists());
}

#[tokio::test]
async fn existing_data_is_replaced_only_with_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("case.zip");
    std::fs::write(&path, backup(dir.path()).await).unwrap();

    let db = database().await;
    db.set_setting("site.title", "Current").await.unwrap();
    let files = storage(&dir.path().join("target"));
    let schemas = HashMap::new();
    let options = |overwrite| RestoreOptions {
        include_database: true,
        include_storage: true,
        overwrite,
    };

    let error = restore_from_file(&db, &files, &schemas, &options(false), &path)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(db.list_settings().await.unwrap()["site.title"], "Current");

    restore_from_file(&db, &files, &schemas, &options(true), &path)
        .await
        .unwrap();
    assert_eq!(db.list_settings().await.unwrap()["site.title"], "Original");
}
