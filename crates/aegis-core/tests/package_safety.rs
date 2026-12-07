//! テーマ・プラグインの ZIP の展開制限と、署名の検査で拒否する条件

use std::io::{Cursor, Write};
use std::path::Path;

use aegis_core::package::{
    extract_zip_safely, generate_ed25519_keypair, sign_package_dir, verify_package_signature,
    PackageSignature, ZipExtractOptions,
};

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, content) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn extract_error(zip: &[u8], options: ZipExtractOptions) -> String {
    let dir = tempfile::tempdir().unwrap();
    extract_zip_safely(zip, dir.path(), Some(options))
        .unwrap_err()
        .to_string()
}

#[test]
fn archives_over_the_limits_are_rejected() {
    let zip = zip_of(&[("a.txt", &[b'a'; 100]), ("b.txt", &[b'b'; 100])]);
    let limits = ZipExtractOptions {
        max_file_size: 100,
        max_total_size: 200,
        max_entries: 2,
    };
    let dir = tempfile::tempdir().unwrap();
    let extracted = extract_zip_safely(&zip, dir.path(), Some(limits.clone())).unwrap();
    assert_eq!(extracted.len(), 2);

    let too_many = ZipExtractOptions {
        max_entries: 1,
        ..limits.clone()
    };
    assert!(extract_error(&zip, too_many).contains("too many entries"));
    let too_large = ZipExtractOptions {
        max_file_size: 99,
        ..limits.clone()
    };
    assert!(extract_error(&zip, too_large).contains("maximum allowed size"));
    let too_large_in_total = ZipExtractOptions {
        max_total_size: 199,
        ..limits
    };
    assert!(extract_error(&zip, too_large_in_total).contains("Total archive size"));
    assert!(extract_error(b"not a zip", ZipExtractOptions::default()).contains("Failed to parse"));
}

fn signed_package() -> (tempfile::TempDir, PackageSignature) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("templates")).unwrap();
    std::fs::write(dir.path().join("templates/index.html"), "hello").unwrap();
    let (private_key, _) = generate_ed25519_keypair().unwrap();
    let signature = sign_package_dir(dir.path(), &private_key).unwrap();
    write_signature(dir.path(), &signature);
    (dir, signature)
}

fn write_signature(dir: &Path, signature: &PackageSignature) {
    std::fs::write(
        dir.join("signature.json"),
        serde_json::to_vec(signature).unwrap(),
    )
    .unwrap();
}

#[test]
fn a_signature_from_a_trusted_key_is_accepted() {
    let (dir, signature) = signed_package();
    let trusted = vec![signature.public_key.to_uppercase()];
    let verified = verify_package_signature(dir.path(), Some(&trusted), true).unwrap();
    assert_eq!(verified, Some(signature.public_key));
}

#[test]
fn changed_or_added_files_break_the_signature() {
    for file in ["templates/index.html", "templates/extra.html"] {
        let (dir, _) = signed_package();
        std::fs::write(dir.path().join(file), "changed").unwrap();
        let error = verify_package_signature(dir.path(), None, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("verification failed"), "{error}");
    }
}

#[test]
fn unusable_signatures_are_rejected() {
    type Break = fn(&mut PackageSignature);
    let cases: [(Break, &str); 6] = [
        (
            |s| s.algorithm = "rsa".into(),
            "Unsupported package signature",
        ),
        (|s| s.public_key = "zz".into(), "Invalid public key hex"),
        (
            |s| s.public_key = "abcd".into(),
            "Invalid public key length",
        ),
        (|s| s.signature = "zz".into(), "Invalid signature hex"),
        (|s| s.signature = "abcd".into(), "Invalid signature length"),
        (
            |s| s.target = "manifest".into(),
            "Unsupported signature target",
        ),
    ];
    for (break_it, expected) in cases {
        let (dir, mut signature) = signed_package();
        break_it(&mut signature);
        write_signature(dir.path(), &signature);
        let error = verify_package_signature(dir.path(), None, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn the_signature_policy_is_enforced() {
    let (dir, _) = signed_package();
    let other = vec![generate_ed25519_keypair().unwrap().1];
    let error = verify_package_signature(dir.path(), Some(&other), true).unwrap_err();
    assert!(error.to_string().contains("not in trusted public keys"));
    let error = verify_package_signature(dir.path(), None, true).unwrap_err();
    assert!(error.to_string().contains("no trusted public keys"));

    std::fs::write(dir.path().join("signature.json"), "{").unwrap();
    let error = verify_package_signature(dir.path(), None, false).unwrap_err();
    assert!(error.to_string().contains("Invalid 'signature.json'"));

    std::fs::remove_file(dir.path().join("signature.json")).unwrap();
    assert_eq!(
        verify_package_signature(dir.path(), None, false).unwrap(),
        None
    );
    let error = verify_package_signature(dir.path(), Some(&other), true).unwrap_err();
    assert!(error.to_string().contains("was not found"));
}
