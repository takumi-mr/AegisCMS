-- 複数台で配る、インストールしたプラグイン・テーマの ZIP（docs/scaling.md）
CREATE TABLE IF NOT EXISTS _aegis_packages (kind TEXT NOT NULL, name TEXT NOT NULL, sha256 TEXT NOT NULL, data BLOB NOT NULL, updated_at TEXT NOT NULL, PRIMARY KEY (kind, name));
