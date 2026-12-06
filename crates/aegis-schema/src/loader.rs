use crate::definition::SchemaDefinition;
#[cfg(test)]
use crate::definition::{FieldDefinition, FieldType};
use aegis_core::{AegisError, Result};
use std::path::Path;

pub struct SchemaLoader;

impl SchemaLoader {
    pub fn load_from_str(yaml_content: &str) -> Result<SchemaDefinition> {
        let schema = serde_saphyr::from_str::<SchemaDefinition>(yaml_content)
            .map(SchemaDefinition::with_builtin_fields)
            .map(SchemaDefinition::resolve_public_path)
            .map_err(|e| AegisError::Schema(format!("Failed to parse schema YAML: {}", e)))?;
        schema.validate_fields().map_err(AegisError::Schema)?;
        schema.validate_public_path().map_err(AegisError::Schema)?;
        Ok(schema)
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<SchemaDefinition> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| AegisError::Schema(format!("Failed to read schema file: {}", e)))?;
        Self::load_from_str(&content)
    }

    pub fn load_dir<P: AsRef<Path>>(dir: P) -> Result<Vec<SchemaDefinition>> {
        let mut schemas = Vec::new();
        let path = dir.as_ref();
        if !path.exists() {
            return Ok(schemas);
        }

        for entry in walkdir::WalkDir::new(path)
            .sort_by_file_name()
            .min_depth(1)
            .max_depth(2)
        {
            let entry = entry.map_err(|e| AegisError::Schema(e.to_string()))?;
            let file_path = entry.path();
            if file_path.is_file() {
                if let Some(ext) = file_path.extension() {
                    if ext == "yaml" || ext == "yml" {
                        tracing::info!("Loading schema from {:?}", file_path);
                        let schema = Self::load_from_file(file_path)?;
                        schemas.push(schema);
                    }
                }
            }
        }

        schemas.sort_by(|a, b| a.content_type.cmp(&b.content_type));
        Self::check_public_paths(&schemas)?;
        Ok(schemas)
    }

    /// 同じ URL を 2 つの型が使うと、片方の詳細ページが開けなくなる。記事の既定（`/articles`）も数える
    pub fn check_public_paths(schemas: &[SchemaDefinition]) -> Result<()> {
        let mut used: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for schema in schemas {
            let path = match (schema.public_path.as_deref(), schema.content_type.as_str()) {
                (Some(p), _) => Some(p),
                (None, "article") => Some("/articles"),
                _ => None,
            };
            if let Some(path) = path {
                if let Some(other) = used.insert(path, schema.content_type.as_str()) {
                    return Err(AegisError::Schema(format!(
                        "schemas '{}' and '{}' use the same public_path '{}'",
                        other, schema.content_type, path
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_dir_deterministic_sorting() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let dir_path = temp_dir.path();

        // Create schema files in an order opposite to content_type sorting
        std::fs::write(
            dir_path.join("01_product.yaml"),
            "content_type: product\nlabel: Product\n",
        )
        .unwrap();
        std::fs::write(
            dir_path.join("02_page.yaml"),
            "content_type: page\nlabel: Page\n",
        )
        .unwrap();
        std::fs::write(
            dir_path.join("03_category.yaml"),
            "content_type: category\nlabel: Category\n",
        )
        .unwrap();
        std::fs::write(
            dir_path.join("04_article.yaml"),
            "content_type: article\nlabel: Article\n",
        )
        .unwrap();

        let schemas = SchemaLoader::load_dir(dir_path).expect("load_dir should succeed");
        let content_types: Vec<&str> = schemas.iter().map(|s| s.content_type.as_str()).collect();
        assert_eq!(
            content_types,
            vec!["article", "category", "page", "product"]
        );
    }

    #[test]
    fn builtin_fields_are_added_to_every_schema_and_override_yaml() {
        let plain = SchemaLoader::load_from_str("content_type: page\nlabel: Page\n").unwrap();
        assert_eq!(plain.fields.len(), 4);
        assert_eq!(plain.fields[0], FieldDefinition::builtin_category());
        assert_eq!(plain.fields[1], FieldDefinition::builtin_access());
        assert_eq!(plain.fields[2], FieldDefinition::builtin_access_password());
        assert_eq!(plain.fields[3], FieldDefinition::builtin_purchase_price());

        // YAML に書かれていても重複せず、組み込みの定義に揃う
        let yaml = "content_type: article\nlabel: A\nfields:\n  - name: category_id\n    type: string\n  - name: access\n    type: integer\n  - name: excerpt\n    type: string\n";
        let schema = SchemaLoader::load_from_str(yaml).unwrap();
        let names: Vec<&str> = schema.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "category_id",
                "access",
                "access_password",
                "purchase_price",
                "excerpt"
            ]
        );
        assert_eq!(schema.fields[0].field_type, FieldType::Relation);
        // 閲覧の制限が YAML の書き違いで外れない（型を変えられない）
        assert_eq!(schema.fields[1].field_type, FieldType::String);
        assert!(!schema.fields[2].public);
        assert_eq!(schema.fields[3].field_type, FieldType::Integer);
    }

    #[test]
    fn translatable_defaults_to_false_and_is_validated() {
        let yaml = "content_type: article\nlabel: A\nfields:\n  - name: excerpt\n    type: string\n    translatable: true\n  - name: sku\n    type: string\n";
        let schema = SchemaLoader::load_from_str(yaml).unwrap();
        let translatable: Vec<&str> = schema
            .fields
            .iter()
            .filter(|f| f.translatable)
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(translatable, vec!["excerpt"]);

        for invalid in [
            "  - name: author\n    type: relation\n    target: author.id\n    translatable: true\n",
            "  - name: i18n_locale\n    type: string\n",
            "  - name: I18N_Source_Id\n    type: string\n",
        ] {
            let yaml = format!("content_type: article\nlabel: A\nfields:\n{invalid}");
            assert!(SchemaLoader::load_from_str(&yaml).is_err(), "{invalid}");
        }
    }

    #[test]
    fn public_path_is_validated() {
        let load = |ct: &str, path: &str| {
            SchemaLoader::load_from_str(&format!(
                "content_type: {ct}
label: X
public_path: \"{path}\"
"
            ))
        };
        assert_eq!(
            load("article", "/news").unwrap().public_path.as_deref(),
            Some("/news")
        );
        assert!(load("works", "/works-2024").is_ok());
        // 1 つの区切りだけ・小文字と数字と -_ だけ
        for bad in ["news", "/", "/a/b", "/News", "/new s", "/-x", "/news/"] {
            assert!(load("works", bad).is_err(), "{bad} should be rejected");
        }
        // サーバーが先に使っている URL
        for reserved in [
            "/api",
            "/category",
            "/tags",
            "/products",
            "/uploads",
            "/wp-admin",
        ] {
            assert!(load("works", reserved).is_err(), "{reserved} is reserved");
        }
        // 公開ページを別に持つ型には付けられない
        assert!(load("page", "/p").is_err());
        assert!(load("category", "/c").is_err());
    }

    #[test]
    fn public_path_auto_uses_the_content_type_name() {
        let load = |yaml: &str| SchemaLoader::load_from_str(yaml);
        for value in ["auto", "true"] {
            let schema = load(&format!(
                "content_type: case_study
label: C
public_path: {value}
"
            ))
            .unwrap();
            assert_eq!(schema.public_path.as_deref(), Some("/case_study"));
        }
        let off = load(
            "content_type: works
label: W
public_path: false
",
        )
        .unwrap();
        assert_eq!(off.public_path, None);
        // 予約済みの名前や、公開ページを別に持つ型では使えない
        assert!(load(
            "content_type: tags
label: T
public_path: auto
"
        )
        .is_err());
        assert!(load(
            "content_type: page
label: P
public_path: auto
"
        )
        .is_err());
        // 型名が URL に使えない文字を含むとき
        assert!(load(
            "content_type: Case.Study
label: C
public_path: auto
"
        )
        .is_err());
    }

    #[test]
    fn duplicate_public_paths_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.yaml"),
            "content_type: works
label: W
public_path: /news
",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("b.yaml"),
            "content_type: article
label: A
public_path: /news
",
        )
        .unwrap();
        let err = SchemaLoader::load_dir(dir.path()).unwrap_err().to_string();
        assert!(err.contains("same public_path"), "{err}");

        // 記事の既定の /articles を、ほかの型が取ることもできない
        std::fs::write(
            dir.path().join("b.yaml"),
            "content_type: article
label: A
",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("a.yaml"),
            "content_type: works
label: W
public_path: /articles
",
        )
        .unwrap();
        assert!(SchemaLoader::load_dir(dir.path()).is_err());
    }

    #[test]
    fn fields_are_public_unless_marked_private() {
        let yaml = "content_type: article\nlabel: A\nfields:\n  - name: excerpt\n    type: string\n  - name: internal_note\n    type: string\n    public: false\n";
        let schema = SchemaLoader::load_from_str(yaml).unwrap();
        let public_of = |name: &str| {
            schema
                .fields
                .iter()
                .find(|f| f.name == name)
                .map(|f| f.public)
        };
        assert_eq!(public_of("excerpt"), Some(true));
        assert_eq!(public_of("internal_note"), Some(false));
        // 組み込みの category_id は常に公開する
        assert_eq!(public_of("category_id"), Some(true));
        assert_eq!(public_of("access"), Some(true));
    }
}
