-- タグの名前と説明の翻訳（docs/i18n.md 4.3）。タグ自体（slug・付いているコンテンツ）は全言語で共通
CREATE TABLE IF NOT EXISTS _aegis_tag_translations (tag_id TEXT NOT NULL, i18n_locale TEXT NOT NULL, name TEXT NOT NULL, description TEXT, updated_at TEXT NOT NULL, PRIMARY KEY (tag_id, i18n_locale));
