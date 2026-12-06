-- 公開の記録に言語の列を足し、公開中の slug の一意を言語ごとにする（docs/i18n.md 3.1）。原文は空文字
-- SQLite は表の制約を外せないので、作り直して入れ替える
CREATE TABLE _aegis_content_publications_new (content_type TEXT NOT NULL, content_id TEXT NOT NULL, revision BIGINT NOT NULL, slug TEXT NOT NULL, title TEXT NOT NULL, status TEXT NOT NULL, published_at TEXT, unpublish_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, category_id TEXT, sort_at TEXT, i18n_locale TEXT NOT NULL DEFAULT '', PRIMARY KEY(content_type, content_id), UNIQUE(content_type, i18n_locale, slug));

INSERT INTO _aegis_content_publications_new (content_type, content_id, revision, slug, title, status, published_at, unpublish_at, created_at, updated_at, category_id, sort_at) SELECT content_type, content_id, revision, slug, title, status, published_at, unpublish_at, created_at, updated_at, category_id, sort_at FROM _aegis_content_publications;

DROP TABLE _aegis_content_publications;

ALTER TABLE _aegis_content_publications_new RENAME TO _aegis_content_publications;

CREATE INDEX idx_content_publications_list ON _aegis_content_publications (content_type, status, created_at, content_id);

CREATE INDEX idx_content_publications_category ON _aegis_content_publications (content_type, status, category_id, created_at, content_id);

CREATE INDEX idx_content_publications_sort ON _aegis_content_publications (content_type, status, sort_at, content_id);

CREATE INDEX idx_content_publications_category_sort ON _aegis_content_publications (content_type, status, category_id, sort_at, content_id);

CREATE INDEX idx_content_publications_slug ON _aegis_content_publications (content_type, slug);
