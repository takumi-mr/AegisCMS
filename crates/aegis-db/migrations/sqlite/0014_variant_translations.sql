-- バリエーションの名前と属性の翻訳（docs/i18n.md 5）。バリエーションの行（価格・在庫・SKU）は全言語で共通
CREATE TABLE IF NOT EXISTS _aegis_product_variant_translations (variant_id TEXT NOT NULL, i18n_locale TEXT NOT NULL, title TEXT NOT NULL, attributes_json TEXT NOT NULL, updated_at TEXT NOT NULL, PRIMARY KEY (variant_id, i18n_locale));
