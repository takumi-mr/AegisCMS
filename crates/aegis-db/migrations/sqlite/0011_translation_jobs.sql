-- 自動翻訳の仕事と、翻訳版ごとの翻訳の記録（docs/i18n.md 6.3・6.5）
CREATE TABLE IF NOT EXISTS _aegis_translation_jobs (id TEXT PRIMARY KEY, content_type TEXT NOT NULL, content_id TEXT NOT NULL, locale TEXT NOT NULL, status TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at TEXT NOT NULL, locked_until TEXT, last_error TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);

CREATE UNIQUE INDEX IF NOT EXISTS idx_aegis_translation_jobs_target ON _aegis_translation_jobs (content_id, locale);

CREATE INDEX IF NOT EXISTS idx_aegis_translation_jobs_due ON _aegis_translation_jobs (status, next_attempt_at);

CREATE TABLE IF NOT EXISTS _aegis_translation_state (translation_id TEXT PRIMARY KEY, segments TEXT NOT NULL, updated_at TEXT NOT NULL);
