//! パッケージ（プラグイン・テーマ）のディレクトリの置き換え。
//!
//! 「古いディレクトリを消してからコピーする」だと、コピーの間はファイルが欠けたり新旧が混ざったりした
//! ディレクトリが見え（配信・読み込みとぶつかる）、コピーに失敗すると元のパッケージも消えたままになる。
//! そこで、同じディレクトリの中の一時ディレクトリにすべてコピーしてから、名前の付け替えで入れ替える。
//! 導入は 1 つずつ行う（同じパッケージを同時に入れても混ざらない）

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// パッケージの導入を 1 つずつにするロック（プラグインとテーマで共有）
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dest_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dest_path)?;
        } else {
            std::fs::copy(entry.path(), dest_path)?;
        }
    }
    Ok(())
}

/// `target` と同じディレクトリの、隠し名の作業用ディレクトリ（同じファイルシステムなので rename できる）
fn sibling(target: &Path, purpose: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(
        ".{name}.{purpose}-{}",
        uuid::Uuid::new_v4().simple()
    ))
}

/// `source` の中身で `target` を置き換える。失敗したら、`target` は元のまま残す
pub(crate) fn replace_package_dir(source: &Path, target: &Path) -> Result<(), String> {
    let _guard = INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let parent = target
        .parent()
        .ok_or_else(|| "The package directory has no parent".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create the packages directory: {}", e))?;

    // 1. 新しい中身を、すべて作業用のディレクトリにコピーする（この間、今のパッケージはそのまま使える）
    let staged = sibling(target, "new");
    if let Err(e) = copy_dir_all(source, &staged) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(format!("Failed to install package files: {}", e));
    }

    // 2. 今のパッケージを退避して、新しい中身を同じ名前にする
    let previous = sibling(target, "old");
    let had_previous = target.exists();
    if had_previous {
        if let Err(e) = std::fs::rename(target, &previous) {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(format!("Failed to move the existing package aside: {}", e));
        }
    }
    if let Err(e) = std::fs::rename(&staged, target) {
        // 入れ替えられなかった: 退避したものを戻す
        if had_previous {
            let _ = std::fs::rename(&previous, target);
        }
        let _ = std::fs::remove_dir_all(&staged);
        return Err(format!("Failed to put the new package in place: {}", e));
    }

    // 3. 退避した古いパッケージを消す（消せなくても、新しいパッケージは入っている）
    if had_previous {
        if let Err(e) = std::fs::remove_dir_all(&previous) {
            tracing::warn!(
                "Could not remove the previous package at {}: {}",
                previous.display(),
                e
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), body).unwrap();
    }

    /// 置き換えたあとは新しい中身だけになり、作業用のディレクトリは残らない
    #[test]
    fn test_replaces_the_whole_directory() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("plugins").join("hello");
        write(&target, "plugin.wasm", "old");
        write(&target, "only-in-old.txt", "old");
        let source = root.path().join("pkg");
        write(&source, "plugin.wasm", "new");
        write(&source.join("assets"), "app.css", "body{}");

        replace_package_dir(&source, &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("plugin.wasm")).unwrap(),
            "new"
        );
        assert!(target.join("assets/app.css").exists());
        assert!(!target.join("only-in-old.txt").exists());
        let leftovers: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["hello".to_string()]);
    }

    /// コピーに失敗したら、元のパッケージはそのまま残る
    #[test]
    fn test_keeps_the_existing_package_when_the_copy_fails() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("plugins").join("hello");
        write(&target, "plugin.wasm", "old");
        let missing = root.path().join("no-such-package");

        assert!(replace_package_dir(&missing, &target).is_err());
        assert_eq!(
            std::fs::read_to_string(target.join("plugin.wasm")).unwrap(),
            "old"
        );
        let entries = std::fs::read_dir(target.parent().unwrap()).unwrap().count();
        assert_eq!(entries, 1);
    }
}
