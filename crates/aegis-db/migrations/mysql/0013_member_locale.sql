-- 会員の言語（登録したときの URL の言語。docs/i18n.md 5）。原文の言語・多言語対応が無効なら空文字
ALTER TABLE _aegis_members ADD COLUMN i18n_locale VARCHAR(16) NOT NULL DEFAULT '';
