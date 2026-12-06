pub mod codegen;
pub mod definition;
pub mod loader;
pub mod migration;
pub mod query;

pub use codegen::{OpenApiGenerator, TypeScriptGenerator};
pub use definition::{
    content_table_name, is_reserved_public_name, is_standard_column, FieldDefinition, FieldType,
    RelationTarget, SchemaDefinition, ACCESS_FIELD, ACCESS_PASSWORD_FIELD, I18N_COLUMNS,
    LOCALE_COLUMN, PURCHASE_PRICE_FIELD, SOURCE_ID_COLUMN, SOURCE_REVISION_COLUMN,
    STANDARD_COLUMNS,
};
pub use loader::SchemaLoader;
pub use migration::{SchemaMigration, SqlDialect};
pub use query::{load_queries, QueryDefinition, QueryLimits, QueryMode};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_schema_and_generate_sql() {
        let yaml = r#"
content_type: article
label: "技術記事"
fields:
  - name: title
    type: string
    required: true
    max_length: 255
    index: true
  - name: slug
    type: string
    required: true
    unique: true
  - name: published_at
    type: timestamp
    nullable: true
    index: true
  - name: tech_category
    type: relation
    target: category.id
  - name: custom_meta
    type: jsonb
"#;

        let schema = SchemaLoader::load_from_str(yaml).expect("YAML parsing should succeed");
        assert_eq!(schema.content_type, "article");
        // YAML の 5 つ + 組み込みの category_id・access・access_password・purchase_price
        assert_eq!(schema.fields.len(), 9);

        // 1. SQLite DDL
        let sqls = SchemaMigration::generate_schema_migration_sql(&schema, SqlDialect::Sqlite);
        assert!(!sqls.is_empty());
        let create_table = &sqls[0];
        assert!(create_table.contains("CREATE TABLE IF NOT EXISTS content_article"));
        assert!(create_table.contains("tech_category TEXT"));
        assert!(create_table.contains("custom_meta TEXT"));

        // インデックス確認
        let indices_joined = sqls[1..].join("\n");
        assert!(indices_joined.contains("idx_content_article_slug"));

        // 2. Postgres DDL
        let pg_sqls = SchemaMigration::generate_schema_migration_sql(&schema, SqlDialect::Postgres);
        assert!(pg_sqls[0].contains("custom_meta JSONB"));
        assert!(pg_sqls[0].contains("id VARCHAR(64) PRIMARY KEY"));

        // 3. MySQL DDL
        let mysql_sqls = SchemaMigration::generate_schema_migration_sql(&schema, SqlDialect::MySql);
        assert!(mysql_sqls[0].contains("custom_meta JSON"));
        assert!(mysql_sqls[0].contains("blocks_json LONGTEXT NOT NULL"));

        // リレーション定義の解決確認
        let relations = schema.relation_fields();
        assert_eq!(relations.len(), 2);
        assert_eq!(relations[0].0.name, "category_id");
        assert_eq!(relations[1].0.name, "tech_category");
        assert_eq!(relations[1].1.content_type, "category");
        assert_eq!(relations[1].1.field, "id");
    }

    /// `CREATE TABLE` と、後から足す `ALTER TABLE ADD COLUMN` は同じ列の型を使う
    #[test]
    fn test_column_type_is_what_create_table_uses() {
        let yaml = "content_type: item\nlabel: Item\nfields:\n  - name: a_string\n    type: string\n  - name: a_text\n    type: text\n  - name: an_int\n    type: integer\n  - name: a_flag\n    type: boolean\n  - name: a_time\n    type: timestamp\n  - name: a_ref\n    type: relation\n    target: item.id\n  - name: a_json\n    type: jsonb\n";
        let schema = SchemaLoader::load_from_str(yaml).unwrap();
        for dialect in [SqlDialect::Sqlite, SqlDialect::Postgres, SqlDialect::MySql] {
            let (create, _) = SchemaMigration::generate_create_table(&schema, dialect);
            for field in schema.fields.iter().filter(|f| f.name != "category_id") {
                let expected = format!(
                    "{} {}",
                    field.name,
                    SchemaMigration::column_type(field.field_type, dialect)
                );
                assert!(
                    create.contains(&expected),
                    "{dialect:?}: {expected} in {create}"
                );
            }
        }
    }

    #[test]
    fn test_required_fields_get_type_appropriate_defaults() {
        let yaml = r#"
content_type: product
label: "商品"
fields:
  - name: sku
    type: string
    required: true
  - name: description
    type: text
    required: true
  - name: stock
    type: integer
    required: true
  - name: on_sale
    type: boolean
    required: true
  - name: specs
    type: jsonb
    required: true
"#;
        let schema = SchemaLoader::load_from_str(yaml).unwrap();

        let (sqlite, _) = SchemaMigration::generate_create_table(&schema, SqlDialect::Sqlite);
        assert!(sqlite.contains("sku TEXT NOT NULL DEFAULT ''"));
        assert!(sqlite.contains("stock INTEGER NOT NULL DEFAULT 0"));
        assert!(sqlite.contains("on_sale INTEGER NOT NULL DEFAULT 0"));
        assert!(sqlite.contains("specs TEXT NOT NULL DEFAULT '{}'"));

        let (pg, _) = SchemaMigration::generate_create_table(&schema, SqlDialect::Postgres);
        assert!(pg.contains("sku VARCHAR(255) NOT NULL DEFAULT ''"));
        assert!(pg.contains("description TEXT NOT NULL DEFAULT ''"));
        assert!(pg.contains("stock BIGINT NOT NULL DEFAULT 0"));
        assert!(pg.contains("on_sale BOOLEAN NOT NULL DEFAULT FALSE"));
        assert!(pg.contains("specs JSONB NOT NULL DEFAULT '{}'"));

        let (mysql, _) = SchemaMigration::generate_create_table(&schema, SqlDialect::MySql);
        assert!(mysql.contains("sku VARCHAR(255) NOT NULL DEFAULT ''"));
        assert!(mysql.contains("description LONGTEXT NOT NULL,"));
        assert!(mysql.contains("stock BIGINT NOT NULL DEFAULT 0"));
        assert!(mysql.contains("on_sale BOOLEAN NOT NULL DEFAULT FALSE"));
        assert!(mysql.contains("specs JSON NOT NULL\n"));
    }
}
