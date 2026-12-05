use aegis_core::time::TimestampExt;
use aegis_core::{
    guess_content_type, AegisError, Result, StorageBackend, StorageMeta, StorageObject,
};
use async_trait::async_trait;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LocalStorageBackend {
    pub upload_dir: PathBuf,
    pub public_url_prefix: String,
}

impl LocalStorageBackend {
    pub fn new(upload_dir: impl AsRef<Path>, public_url_prefix: impl Into<String>) -> Self {
        Self {
            upload_dir: upload_dir.as_ref().to_path_buf(),
            public_url_prefix: public_url_prefix.into(),
        }
    }

    fn private_contact_dir(&self) -> Result<PathBuf> {
        let name = self.upload_dir.file_name().ok_or_else(|| {
            AegisError::Config("The local upload directory must have a name".to_string())
        })?;
        let mut private_name = name.to_os_string();
        private_name.push(".contact-private");
        Ok(self.upload_dir.with_file_name(private_name))
    }

    pub(crate) fn prepare_private_contact_dir(&self) -> Result<()> {
        let private = self.private_contact_dir()?;
        let private_exists = match std::fs::symlink_metadata(&private) {
            Ok(metadata) if metadata.is_dir() => true,
            Ok(_) => {
                return Err(AegisError::Config(format!(
                    "The private contact storage path must be a directory: {}",
                    private.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        let legacy = self.upload_dir.join("contact");
        let legacy_metadata = match std::fs::symlink_metadata(&legacy) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        if !legacy_metadata.is_dir() || private_exists {
            return Err(AegisError::Config(format!(
                "Cannot move legacy contact attachments from {} to {}; check both paths",
                legacy.display(),
                private.display()
            )));
        }
        match std::fs::rename(&legacy, &private) {
            Ok(()) => Ok(()),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && private.is_dir()
                    && !legacy.exists() =>
            {
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn resolve_path(&self, key: &str) -> Result<PathBuf> {
        let clean_key = key.trim_start_matches('/').trim_start_matches('\\');
        // パストラバーサル防止: ".." に加え、絶対パス（Windows のドライブレター `C:\...`・UNC パス
        // `\\host\share\...` を含む）と NTFS の代替データストリーム（`:`）も拒否する。
        // `PathBuf::join` は引数が絶対パスのとき `upload_dir` を無視してその絶対パスをそのまま返すため、
        // ここで弾かないと `upload_dir` の外に書込み・削除ができてしまう。
        if clean_key.contains("..") || clean_key.contains(':') || Path::new(clean_key).is_absolute()
        {
            return Err(AegisError::Config(
                "Path traversal detected in storage key".to_string(),
            ));
        }
        let (root, relative) = if let Some(private_key) = clean_key.strip_prefix("contact/") {
            (self.private_contact_dir()?, private_key)
        } else {
            (self.upload_dir.clone(), clean_key)
        };
        let resolved = root.join(relative);
        // 多重防御: 上記のチェックをすべて回避する入力があっても、結合結果が `upload_dir` 配下から
        // 外れていれば拒否する。
        if !resolved.starts_with(&root) {
            return Err(AegisError::Config(
                "Path traversal detected in storage key".to_string(),
            ));
        }
        Ok(resolved)
    }
}

#[async_trait]
impl StorageBackend for LocalStorageBackend {
    async fn put(&self, key: &str, data: &[u8], content_type: &str) -> Result<StorageMeta> {
        let path = self.resolve_path(key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| {
                AegisError::Database(format!("Failed to create storage dir: {}", e))
            })?;
        }

        tokio::fs::write(&path, data)
            .await
            .map_err(|e| AegisError::Database(format!("Failed to write file to storage: {}", e)))?;

        let url = self.public_url(key);
        Ok(StorageMeta {
            key: key.to_string(),
            url,
            size: data.len(),
            content_type: content_type.to_string(),
        })
    }

    async fn put_if_absent(
        &self,
        key: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<Option<StorageMeta>> {
        let path = self.resolve_path(key)?;
        let parent = path.parent().ok_or_else(|| {
            AegisError::Config("Storage destination has no parent directory".to_string())
        })?;
        let parent = parent.to_path_buf();
        let data = data.to_vec();
        let size = data.len();
        let created = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&data)?;
            match file.persist_noclobber(path) {
                Ok(_) => Ok(true),
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                Err(error) => Err(error.error),
            }
        })
        .await
        .map_err(|e| AegisError::Internal(format!("Storage write task failed: {e}")))??;
        Ok(created.then(|| StorageMeta {
            key: key.to_string(),
            url: self.public_url(key),
            size,
            content_type: content_type.to_string(),
        }))
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>> {
        let path = self.resolve_path(key)?;
        tokio::fs::read(&path)
            .await
            .map_err(|e| AegisError::Database(format!("Failed to read file from storage: {}", e)))
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let path = self.resolve_path(key)?;
        if path.exists() {
            tokio::fs::remove_file(&path).await.map_err(|e| {
                AegisError::Database(format!("Failed to delete file from storage: {}", e))
            })?;
        }
        Ok(())
    }

    async fn exists(&self, key: &str) -> Result<bool> {
        Ok(tokio::fs::metadata(self.resolve_path(key)?)
            .await
            .is_ok_and(|m| m.is_file()))
    }

    async fn list(&self, prefix: &str, max_objects: usize) -> Result<Vec<StorageObject>> {
        let mut objects = Vec::new();
        // 再帰ではなくスタックで走査する（隠しファイル・シンボリックリンクは対象外）
        let mut dirs = Vec::new();
        let private_contact_dir = self.private_contact_dir()?;
        if private_contact_dir.is_dir()
            && ("contact/".starts_with(prefix) || prefix.starts_with("contact/"))
        {
            dirs.push((private_contact_dir, "contact/".to_string()));
        }
        if self.upload_dir.is_dir() {
            dirs.push((self.upload_dir.clone(), String::new()));
        }
        while let Some((dir, dir_key)) = dirs.pop() {
            let mut entries = tokio::fs::read_dir(&dir)
                .await
                .map_err(|e| AegisError::Database(format!("Failed to read storage dir: {}", e)))?;
            while let Some(entry) = entries.next_entry().await.map_err(|e| {
                AegisError::Database(format!("Failed to read storage dir entry: {}", e))
            })? {
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if name.starts_with('.')
                    || (dir_key.is_empty() && name.eq_ignore_ascii_case("contact"))
                {
                    continue;
                }
                let key = format!("{}{}", dir_key, name);
                let file_type = entry.file_type().await.map_err(|e| {
                    AegisError::Database(format!("Failed to stat storage entry: {}", e))
                })?;
                if file_type.is_dir() {
                    // プレフィックスに一致し得ないディレクトリは降りない
                    let dir_prefix = format!("{}/", key);
                    if dir_prefix.starts_with(prefix) || prefix.starts_with(&dir_prefix) {
                        dirs.push((entry.path(), dir_prefix));
                    }
                } else if file_type.is_file() && key.starts_with(prefix) {
                    let metadata = entry.metadata().await.map_err(|e| {
                        AegisError::Database(format!("Failed to stat storage entry: {}", e))
                    })?;
                    let last_modified = metadata
                        .modified()
                        .ok()
                        .and_then(|t| jiff::Timestamp::try_from(t).ok())
                        .map(|t| t.to_rfc3339_secs());
                    objects.push(StorageObject {
                        url: self.public_url(&key),
                        size: metadata.len(),
                        content_type: guess_content_type(&key).to_string(),
                        last_modified,
                        key,
                    });
                    if objects.len() >= max_objects {
                        return Ok(objects);
                    }
                }
            }
        }
        Ok(objects)
    }

    fn public_url(&self, key: &str) -> String {
        let clean_key = key.trim_start_matches('/');
        if clean_key.starts_with("contact/") {
            return String::new();
        }
        let prefix = self.public_url_prefix.trim_end_matches('/');
        format!("{}/{}", prefix, clean_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn moves_legacy_attachments_and_keeps_their_backup_keys() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = dir.path().join("uploads");
        let legacy = uploads.join("contact/message");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("file.pdf"), b"attachment").unwrap();
        let storage = LocalStorageBackend::new(&uploads, "/uploads");

        storage.prepare_private_contact_dir().unwrap();
        storage.prepare_private_contact_dir().unwrap();
        assert!(!legacy.exists());
        let key = "contact/message/file.pdf";
        assert_eq!(storage.get(key).await.unwrap(), b"attachment");
        assert!(storage.public_url(key).is_empty());
        let backup_objects = storage.list("", 10).await.unwrap();
        assert_eq!(backup_objects.len(), 1);
        assert_eq!(backup_objects[0].key, key);
    }

    #[tokio::test]
    async fn conditional_writes_keep_the_first_object() {
        let dir = tempfile::tempdir().unwrap();
        let storage = LocalStorageBackend::new(dir.path().join("uploads"), "/uploads");
        let key = "image.png";
        let (first, second) = tokio::join!(
            storage.put_if_absent(key, b"first", "image/png"),
            storage.put_if_absent(key, b"second", "image/png"),
        );
        let first_won = first.unwrap().is_some();
        assert_ne!(first_won, second.unwrap().is_some());
        let expected: &[u8] = if first_won { b"first" } else { b"second" };
        assert_eq!(storage.get(key).await.unwrap(), expected);
    }

    /// `..`、Windows のドライブレター絶対パス（`C:\...`）、NTFS の代替データストリーム（`:`）のいずれも
    /// `upload_dir` の外へは書込みできないことを確認する（ローカルのペネトレーションテストで見つかった、
    /// Windows のパスでストレージの外に書き込めた問題の回帰テスト）。
    #[tokio::test]
    async fn test_resolve_path_rejects_traversal_and_absolute_keys() {
        let temp_dir =
            std::env::temp_dir().join(format!("aegis_test_storage_{}", uuid::Uuid::new_v4()));
        let storage = LocalStorageBackend::new(&temp_dir, "/uploads");

        let malicious_keys = [
            "../secret.txt",
            "a/../../b.png",
            "..",
            r"C:\Windows\win.ini",
            "C:/Windows/win.ini",
            "image.png:hidden-stream",
        ];
        for key in malicious_keys {
            let err = storage
                .put(key, b"pwned", "text/plain")
                .await
                .expect_err(&format!("key {:?} should be rejected", key));
            assert!(
                matches!(err, AegisError::Config(_)),
                "key {:?} should fail resolve_path validation, got {:?}",
                key,
                err
            );
        }
        // アップロード先ディレクトリは作られていないはず
        assert!(!temp_dir.exists());

        // UNC パス（`\\host\share\...`）は先頭の `\` がすべて除去されるため、もともと
        // `upload_dir` の外には出ない（相対パスの一部として扱われ、配下に書き込まれる）
        let unc_like_key = r"\\attacker-host\share\evil.txt";
        storage
            .put(unc_like_key, b"harmless-because-relative", "text/plain")
            .await
            .expect("a UNC-shaped key degrades to a relative path and stays inside upload_dir");
        assert!(storage.get(unc_like_key).await.is_ok());

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }

    #[tokio::test]
    async fn test_local_storage_lifecycle() {
        let temp_dir =
            std::env::temp_dir().join(format!("aegis_test_storage_{}", uuid::Uuid::new_v4()));
        let storage = LocalStorageBackend::new(&temp_dir, "/uploads");

        let key = "images/sample.txt";
        let content = b"Hello, AegisCMS Storage!";

        // 1. Put
        let meta = storage
            .put(key, content, "text/plain")
            .await
            .expect("put should succeed");
        assert_eq!(meta.key, key);
        assert_eq!(meta.size, content.len());
        assert_eq!(meta.url, "/uploads/images/sample.txt");

        // 2. Get
        let fetched = storage.get(key).await.expect("get should succeed");
        assert_eq!(fetched, content);

        // 3. Delete
        storage.delete(key).await.expect("delete should succeed");
        let get_after_del = storage.get(key).await;
        assert!(get_after_del.is_err());

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }

    #[tokio::test]
    async fn test_local_storage_list() {
        let temp_dir =
            std::env::temp_dir().join(format!("aegis_test_storage_{}", uuid::Uuid::new_v4()));
        let storage = LocalStorageBackend::new(&temp_dir, "/uploads/");

        // アップロードディレクトリが未作成でも空一覧を返す
        assert!(storage.list("", 100).await.unwrap().is_empty());

        storage
            .put("2026/09/a-old.png", b"old", "image/png")
            .await
            .unwrap();
        storage
            .put("2026/10/b-new.jpg", b"newer", "image/jpeg")
            .await
            .unwrap();
        storage
            .put("docs/report.pdf", b"pdf", "application/pdf")
            .await
            .unwrap();
        tokio::fs::write(temp_dir.join("2026/10/.DS_Store"), b"x")
            .await
            .unwrap();

        let mut all = storage.list("", 100).await.unwrap();
        all.sort_by(|a, b| a.key.cmp(&b.key));
        let keys: Vec<&str> = all.iter().map(|o| o.key.as_str()).collect();
        assert_eq!(
            keys,
            ["2026/09/a-old.png", "2026/10/b-new.jpg", "docs/report.pdf"]
        );
        assert_eq!(all[1].url, "/uploads/2026/10/b-new.jpg");
        assert_eq!(all[1].size, 5);
        assert_eq!(all[1].content_type, "image/jpeg");
        assert!(all[1].last_modified.is_some());

        let in_2026 = storage.list("2026/", 100).await.unwrap();
        assert_eq!(in_2026.len(), 2);
        let october = storage.list("2026/10", 100).await.unwrap();
        assert_eq!(october.len(), 1);
        assert_eq!(october[0].key, "2026/10/b-new.jpg");

        assert_eq!(storage.list("", 2).await.unwrap().len(), 2);

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }
}
