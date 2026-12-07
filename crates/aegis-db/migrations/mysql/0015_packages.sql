-- 複数台で配る、インストールしたプラグイン・テーマの ZIP（docs/scaling.md）
CREATE TABLE IF NOT EXISTS _aegis_packages (kind VARCHAR(16) NOT NULL, name VARCHAR(255) NOT NULL, sha256 VARCHAR(64) NOT NULL, data MEDIUMBLOB NOT NULL, updated_at VARCHAR(64) NOT NULL, PRIMARY KEY (kind, name));
