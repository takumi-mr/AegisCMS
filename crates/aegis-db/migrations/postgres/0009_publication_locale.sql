-- 公開の記録に言語の列を足し、公開中の slug の一意を言語ごとにする（docs/i18n.md 3.1）。原文は空文字
ALTER TABLE _aegis_content_publications ADD COLUMN i18n_locale TEXT NOT NULL DEFAULT '';

CREATE UNIQUE INDEX uq_aegis_content_publication_locale_slug ON _aegis_content_publications (content_type, i18n_locale, slug);

ALTER TABLE _aegis_content_publications DROP CONSTRAINT IF EXISTS _aegis_content_publications_content_type_slug_key;

CREATE INDEX idx_content_publications_slug ON _aegis_content_publications (content_type, slug);
