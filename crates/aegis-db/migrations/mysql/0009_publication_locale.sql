-- 公開の記録に言語の列を足し、公開中の slug の一意を言語ごとにする（docs/i18n.md 3.1）。原文は空文字
-- 1 つの文にして、途中で止まった状態を残さない
ALTER TABLE _aegis_content_publications ADD COLUMN i18n_locale VARCHAR(16) NOT NULL DEFAULT '', ADD UNIQUE KEY uq_aegis_content_publication_locale_slug (content_type, i18n_locale, slug), ADD KEY idx_content_publications_slug (content_type, slug), DROP INDEX uq_aegis_content_publication_slug;
