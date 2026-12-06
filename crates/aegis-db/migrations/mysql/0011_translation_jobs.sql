-- 自動翻訳の仕事と、翻訳版ごとの翻訳の記録（docs/i18n.md 6.3・6.5）
CREATE TABLE IF NOT EXISTS _aegis_translation_jobs (id VARCHAR(255) PRIMARY KEY, content_type VARCHAR(255) NOT NULL, content_id VARCHAR(255) NOT NULL, locale VARCHAR(64) NOT NULL, status VARCHAR(32) NOT NULL, attempts BIGINT NOT NULL DEFAULT 0, next_attempt_at VARCHAR(64) NOT NULL, locked_until VARCHAR(64), last_error TEXT, created_at VARCHAR(64) NOT NULL, updated_at VARCHAR(64) NOT NULL);

CREATE UNIQUE INDEX idx_aegis_translation_jobs_target ON _aegis_translation_jobs (content_id, locale);

CREATE INDEX idx_aegis_translation_jobs_due ON _aegis_translation_jobs (status, next_attempt_at);

CREATE TABLE IF NOT EXISTS _aegis_translation_state (translation_id VARCHAR(255) PRIMARY KEY, segments LONGTEXT NOT NULL, updated_at VARCHAR(64) NOT NULL);
