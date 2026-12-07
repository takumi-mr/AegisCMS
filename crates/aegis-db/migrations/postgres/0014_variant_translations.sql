-- バリエーションの名前と属性の翻訳（docs/i18n.md 5）。バリエーションの行（価格・在庫・SKU）は全言語で共通
CREATE TABLE IF NOT EXISTS _aegis_product_variant_translations (variant_id VARCHAR(255) NOT NULL, i18n_locale VARCHAR(64) NOT NULL, title VARCHAR(255) NOT NULL, attributes_json TEXT NOT NULL, updated_at VARCHAR(255) NOT NULL, PRIMARY KEY (variant_id, i18n_locale));
