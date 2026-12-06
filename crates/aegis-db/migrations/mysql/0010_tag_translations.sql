-- タグの名前と説明の翻訳（docs/i18n.md 4.3）。タグ自体（slug・付いているコンテンツ）は全言語で共通
CREATE TABLE IF NOT EXISTS _aegis_tag_translations (tag_id VARCHAR(255) NOT NULL, i18n_locale VARCHAR(64) NOT NULL, name VARCHAR(255) NOT NULL, description TEXT, updated_at VARCHAR(255) NOT NULL, PRIMARY KEY (tag_id, i18n_locale));
