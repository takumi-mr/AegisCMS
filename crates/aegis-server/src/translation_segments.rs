//! 自動翻訳で、コンテンツから訳す文字列（segment）を取り出し、訳を戻し、訳を検査する（docs/i18n.md の 6.2・6.5）。
//!
//! 取り出す文字列: タイトル、`translatable` な `string` / `text` フィールド、本文のテキスト（段落・見出し・
//! リスト・引用・注記・折りたたみ・表のセル・脚注・画像の代替テキスト・`core/html`）。取り出さないもの:
//! コードブロック、空の文字列、URL だけの文字列、マニフェストで `translatable` と宣言していないカスタムブロックの値。
//!
//! 文字列の `id`: `title`、`f:<フィールド名>`、`b:<ブロックの位置>:<項目>`（位置は `2.1` のように、
//! 本文の上から数えた番号を `.` でつないだもの）。本文の構造が同じなら、原文と翻訳版で同じ `id` になる。

use std::collections::{BTreeMap, HashMap};

use aegis_ast::BlockNode;
use aegis_core::{Segment, SegmentFormat};
use aegis_schema::{FieldType, SchemaDefinition};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 訳す内容の入れ物。タイトル・フィールド・本文
#[derive(Debug, Clone, PartialEq)]
pub struct Translatable {
    pub title: String,
    /// `translatable` なフィールドの値
    pub fields: HashMap<String, serde_json::Value>,
    pub blocks: Vec<BlockNode>,
}

/// カスタムブロックの名前（`<プラグイン>/<ブロック>`）ごとの、訳す属性の名前
pub type CustomBlockInputs = HashMap<String, Vec<String>>;

/// 文字列をたどる共通の処理。`visit` は文字列ごとに `id`・形式・値の参照を受け取る
fn walk(
    content: &mut Translatable,
    schema: &SchemaDefinition,
    custom: &CustomBlockInputs,
    visit: &mut dyn FnMut(String, SegmentFormat, &mut String),
) {
    let mut emit = |id: String, format: SegmentFormat, text: &mut String| {
        if is_translatable_text(text) {
            visit(id, format, text);
        }
    };
    emit(
        "title".to_string(),
        SegmentFormat::Plain,
        &mut content.title,
    );
    for field in schema
        .fields
        .iter()
        .filter(|f| f.translatable && matches!(f.field_type, FieldType::String | FieldType::Text))
    {
        if let Some(serde_json::Value::String(text)) = content.fields.get_mut(&field.name) {
            emit(format!("f:{}", field.name), SegmentFormat::Plain, text);
        }
    }
    walk_blocks(&mut content.blocks, "", custom, &mut emit);
}

fn walk_blocks(
    nodes: &mut [BlockNode],
    prefix: &str,
    custom: &CustomBlockInputs,
    emit: &mut dyn FnMut(String, SegmentFormat, &mut String),
) {
    for (i, node) in nodes.iter_mut().enumerate() {
        let path = if prefix.is_empty() {
            i.to_string()
        } else {
            format!("{prefix}.{i}")
        };
        walk_node(node, &path, custom, emit);
        walk_blocks(&mut node.children, &path, custom, emit);
    }
}

fn attr_text<'a>(node: &'a mut BlockNode, key: &str) -> Option<&'a mut String> {
    match node.attributes.get_mut(key) {
        Some(serde_json::Value::String(text)) => Some(text),
        _ => None,
    }
}

fn walk_node(
    node: &mut BlockNode,
    path: &str,
    custom: &CustomBlockInputs,
    emit: &mut dyn FnMut(String, SegmentFormat, &mut String),
) {
    let text_attrs: &[&str] = match node.name.as_str() {
        "core/paragraph" | "core/heading" | "core/list-item" | "core/footnote" => &[],
        "core/quote" => &["cite"],
        "core/callout" => &["title"],
        "core/details" => &["summary"],
        "core/image" => &["alt"],
        "core/html" => {
            if let Some(text) = node.text.as_mut() {
                emit(format!("b:{path}:text"), SegmentFormat::Html, text);
            }
            return;
        }
        "core/table" => {
            if let Some(serde_json::Value::Array(rows)) = node.attributes.get_mut("rows") {
                for (r, row) in rows.iter_mut().enumerate() {
                    let Some(cells) = row.as_array_mut() else {
                        continue;
                    };
                    for (c, cell) in cells.iter_mut().enumerate() {
                        if let serde_json::Value::String(text) = cell {
                            emit(format!("b:{path}:cell.{r}.{c}"), SegmentFormat::Plain, text);
                        }
                    }
                }
            }
            return;
        }
        // コード・区切り・目次・有料の区切りなど、訳す文字列を持たないもの
        "core/code" | "core/separator" | "core/toc" | "core/paywall" => return,
        name => {
            // カスタムブロック: マニフェストで訳すと宣言した入力だけ
            if let Some(inputs) = custom.get(name) {
                for input in inputs {
                    if let Some(text) = attr_text(node, input) {
                        emit(format!("b:{path}:attr.{input}"), SegmentFormat::Plain, text);
                    }
                }
            }
            return;
        }
    };
    if let Some(text) = node.text.as_mut() {
        emit(format!("b:{path}:text"), SegmentFormat::Plain, text);
    }
    for key in text_attrs {
        if let Some(text) = attr_text(node, key) {
            emit(format!("b:{path}:attr.{key}"), SegmentFormat::Plain, text);
        }
    }
}

/// 訳す価値のある文字列か。空・URL だけのものは訳さない
pub fn is_translatable_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let is_url = (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.chars().any(char::is_whitespace);
    !is_url
}

/// 訳す文字列を、本文の順に取り出す
pub fn extract(
    content: &Translatable,
    schema: &SchemaDefinition,
    custom: &CustomBlockInputs,
) -> Vec<Segment> {
    let mut copy = content.clone();
    let mut segments = Vec::new();
    walk(&mut copy, schema, custom, &mut |id, format, text| {
        segments.push(Segment {
            id,
            text: text.clone(),
            format,
        });
    });
    segments
}

/// 訳した文字列（`id` → 訳）を戻す。`id` が無い文字列はそのまま
pub fn apply(
    content: &mut Translatable,
    schema: &SchemaDefinition,
    custom: &CustomBlockInputs,
    translated: &HashMap<String, String>,
) {
    walk(content, schema, custom, &mut |id, _, text| {
        if let Some(new) = translated.get(&id) {
            *text = new.clone();
        }
    });
}

/// 本文の構造（ブロックの位置と名前）。原文と翻訳版で違えば、`id` が対応しない
pub fn shape(blocks: &[BlockNode]) -> Vec<String> {
    fn go(nodes: &[BlockNode], prefix: &str, out: &mut Vec<String>) {
        for (i, node) in nodes.iter().enumerate() {
            let path = if prefix.is_empty() {
                i.to_string()
            } else {
                format!("{prefix}.{i}")
            };
            out.push(format!("{path}={}", node.name));
            go(&node.children, &path, out);
        }
    }
    let mut out = Vec::new();
    go(blocks, "", &mut out);
    out
}

/// 文字列の指紋（原文・機械翻訳が、あとで手で直されたかを調べる）
pub fn hash_text(text: &str) -> String {
    hex::encode(&Sha256::digest(text.as_bytes())[..12])
}

/// 翻訳版ごとに残す、文字列ごとの指紋
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentState {
    /// 訳したときの原文の指紋
    pub s: String,
    /// 機械翻訳の指紋
    pub m: String,
}

pub type TranslationState = BTreeMap<String, SegmentState>;

pub fn parse_state(json: Option<&str>) -> Option<TranslationState> {
    serde_json::from_str(json?).ok()
}

/// 訳の検査。通らなければ理由を返す
pub fn check_translation(segment: &Segment, translated: &str) -> Option<String> {
    if translated.trim().is_empty() {
        return Some(format!("segment {} came back empty", segment.id));
    }
    let matches = match segment.format {
        SegmentFormat::Html => html_tags(&segment.text) == html_tags(translated),
        SegmentFormat::Plain => inline_marks(&segment.text) == inline_marks(translated),
    };
    (!matches).then(|| format!("segment {} lost or changed its markup", segment.id))
}

/// HTML のタグの並び（名前の小文字と、閉じるかどうか。属性は見ない）
fn html_tags(html: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            break;
        };
        let inner = after[..end].trim();
        let (closing, inner) = match inner.strip_prefix('/') {
            Some(inner) => (true, inner),
            None => (false, inner),
        };
        let name: String = inner
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '!')
            .collect::<String>()
            .to_ascii_lowercase();
        if !name.is_empty() {
            tags.push(format!("{}{}", if closing { "/" } else { "" }, name));
        }
        rest = &after[end + 1..];
    }
    tags
}

/// インライン書式（`**` `~~` `` ` `` と、リンク・画像の URL）。訳しても変わらないはず
fn inline_marks(text: &str) -> (usize, usize, usize, Vec<String>) {
    let mut urls = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("](") {
        let after = &rest[start + 2..];
        match after.find(')') {
            Some(end) => {
                urls.push(after[..end].to_string());
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    (
        text.matches("**").count(),
        text.matches("~~").count(),
        text.matches('`').count(),
        urls,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_schema::FieldDefinition;
    use serde_json::json;

    fn schema() -> SchemaDefinition {
        let field = |name: &str, field_type, translatable| FieldDefinition {
            name: name.to_string(),
            field_type,
            required: false,
            nullable: true,
            unique: false,
            index: false,
            max_length: None,
            target: None,
            indexed_paths: vec![],
            public: true,
            translatable,
        };
        SchemaDefinition {
            public_path: None,
            content_type: "article".to_string(),
            label: "Article".to_string(),
            description: None,
            fields: vec![
                field("excerpt", FieldType::Text, true),
                field("sku", FieldType::String, false),
                field("rank", FieldType::Integer, true),
            ],
        }
    }

    fn block(name: &str, text: Option<&str>, attributes: serde_json::Value) -> BlockNode {
        BlockNode {
            name: name.to_string(),
            attributes,
            children: Vec::new(),
            text: text.map(str::to_string),
        }
    }

    fn content() -> Translatable {
        let mut list = block("core/list", None, json!({}));
        list.children = vec![block("core/list-item", Some("One"), json!({}))];
        Translatable {
            title: "Hello".to_string(),
            fields: HashMap::from([
                ("excerpt".to_string(), json!("A summary")),
                ("sku".to_string(), json!("A-1")),
            ]),
            blocks: vec![
                block("core/heading", Some("Intro"), json!({"level": 2})),
                block("core/paragraph", Some("Some **bold** text"), json!({})),
                block("core/paragraph", Some("https://example.com/x"), json!({})),
                block("core/code", Some("let x = 1;"), json!({})),
                block("core/image", None, json!({"src": "/a.png", "alt": "A cat"})),
                list,
                block(
                    "core/table",
                    None,
                    json!({"rows": [["Name", "Qty"], ["Pen", 3]]}),
                ),
                block("core/html", Some("<p>Hi <b>there</b></p>"), json!({})),
                block("acme/card", None, json!({"label": "Buy", "url": "/buy"})),
            ],
        }
    }

    fn ids(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn extracts_text_but_not_code_urls_or_shared_values() {
        let segments = extract(&content(), &schema(), &CustomBlockInputs::new());
        assert_eq!(
            ids(&segments),
            [
                "title",
                "f:excerpt",
                "b:0:text",
                "b:1:text",
                "b:4:attr.alt",
                "b:5.0:text",
                "b:6:cell.0.0",
                "b:6:cell.0.1",
                "b:6:cell.1.0",
                "b:7:text",
            ]
        );
        assert_eq!(segments.last().unwrap().format, SegmentFormat::Html);
    }

    #[test]
    fn custom_blocks_are_translated_only_for_declared_inputs() {
        let custom =
            CustomBlockInputs::from([("acme/card".to_string(), vec!["label".to_string()])]);
        let segments = extract(&content(), &schema(), &custom);
        assert_eq!(ids(&segments).last(), Some(&"b:8:attr.label"));
        assert_eq!(segments.last().unwrap().text, "Buy");
    }

    #[test]
    fn applies_translations_by_id_and_leaves_the_rest() {
        let mut copy = content();
        let translated = HashMap::from([
            ("title".to_string(), "こんにちは".to_string()),
            ("f:excerpt".to_string(), "概要".to_string()),
            ("b:5.0:text".to_string(), "一".to_string()),
            ("b:6:cell.1.0".to_string(), "ペン".to_string()),
        ]);
        apply(&mut copy, &schema(), &CustomBlockInputs::new(), &translated);
        assert_eq!(copy.title, "こんにちは");
        assert_eq!(copy.fields["excerpt"], json!("概要"));
        assert_eq!(copy.fields["sku"], json!("A-1"));
        assert_eq!(copy.blocks[5].children[0].text.as_deref(), Some("一"));
        assert_eq!(copy.blocks[6].attributes["rows"][1], json!(["ペン", 3]));
        assert_eq!(copy.blocks[3].text.as_deref(), Some("let x = 1;"));
        assert_eq!(copy.blocks[0].text.as_deref(), Some("Intro"));
    }

    #[test]
    fn same_structure_gives_the_same_ids_and_shapes() {
        let a = content();
        let mut b = content();
        b.blocks[1].text = Some("別の文章".to_string());
        assert_eq!(shape(&a.blocks), shape(&b.blocks));
        b.blocks.push(block("core/separator", None, json!({})));
        assert_ne!(shape(&a.blocks), shape(&b.blocks));
    }

    #[test]
    fn checks_html_tags_and_inline_marks() {
        let seg = |text: &str, format| Segment {
            id: "x".to_string(),
            text: text.to_string(),
            format,
        };
        let html = seg("<p>Hi <b>there</b></p>", SegmentFormat::Html);
        assert!(check_translation(&html, "<p>やあ <b>そこ</b></p>").is_none());
        assert!(check_translation(&html, "<p>やあ そこ</p>").is_some());
        assert!(check_translation(&html, "<P>やあ <B class=\"x\">そこ</B></P>").is_none());
        let plain = seg(
            "Read **this** [guide](https://e.com/a)",
            SegmentFormat::Plain,
        );
        assert!(check_translation(&plain, "**これ**を [ガイド](https://e.com/a) で").is_none());
        assert!(check_translation(&plain, "これを [ガイド](https://e.com/b) で").is_some());
        assert!(check_translation(&plain, "  ").is_some());
    }

    #[test]
    fn hashes_are_stable_and_state_round_trips() {
        assert_eq!(hash_text("a"), hash_text("a"));
        assert_ne!(hash_text("a"), hash_text("b"));
        let state = TranslationState::from([(
            "title".to_string(),
            SegmentState {
                s: hash_text("a"),
                m: hash_text("b"),
            },
        )]);
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(parse_state(Some(&json)), Some(state));
        assert_eq!(parse_state(None), None);
        assert_eq!(parse_state(Some("nope")), None);
    }
}
