-- 購読者の言語（申し込んだ URL の言語。docs/i18n.md 5）。原文の言語・多言語対応が無効なら空文字
ALTER TABLE _aegis_newsletter_subscribers ADD COLUMN i18n_locale VARCHAR(16) NOT NULL DEFAULT '';
