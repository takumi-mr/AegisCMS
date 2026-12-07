use serde_json::{json, Map, Value};

use super::to_pascal_case;
use crate::definition::{FieldDefinition, FieldType, SchemaDefinition};

pub struct OpenApiGenerator;

impl OpenApiGenerator {
    /// Generate complete OpenAPI 3.1.0 specification as a serde_json::Value.
    pub fn generate_value(schemas: &[SchemaDefinition]) -> Value {
        let mut paths = Map::new();

        // 1. Core Endpoints
        paths.insert(
            "/api/v1/health".to_string(),
            json!({
                "get": {
                    "tags": ["System"],
                    "summary": "Health check",
                    "description": "Check if AegisCMS core service is running. `system`, `version` and `plugin_abi_version` are only returned to an `admin` session.",
                    "responses": {
                        "200": {
                            "description": "Service is healthy",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "status": { "type": "string", "example": "ok" },
                                            "timestamp": { "type": "string", "format": "date-time" },
                                            "system": { "type": "string", "example": "AegisCMS" },
                                            "version": { "type": "string", "example": "0.1.0" },
                                            "plugin_abi_version": { "type": "integer", "example": 1 }
                                        },
                                        "required": ["status", "timestamp"]
                                    }
                                }
                            }
                        }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/schemas".to_string(),
            json!({
                "get": {
                    "tags": ["Schemas"],
                    "summary": "List all content schemas",
                    "description": "Retrieve list of all active declarative schemas loaded by AegisCMS.",
                    "responses": {
                        "200": {
                            "description": "List of schemas",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "required": ["schemas", "total"],
                                        "properties": {
                                            "schemas": {
                                                "type": "array",
                                                "items": { "$ref": "#/components/schemas/SchemaDefinition" }
                                            },
                                            "total": { "type": "integer" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/schemas/{content_type}".to_string(),
            json!({
                "get": {
                    "tags": ["Schemas"],
                    "summary": "Get schema definition",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" },
                            "description": "Content type identifier (e.g. article)"
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Schema definition details",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/SchemaDefinition" }
                                }
                            }
                        },
                        "404": {
                            "description": "Schema not found"
                        }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/contents/{content_type}".to_string(),
            json!({
                "get": {
                    "tags": ["Contents"],
                    "summary": "List contents by content type",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "limit",
                            "in": "query",
                            "required": false,
                            "description": "Page size (at most 500)",
                            "schema": { "type": "integer", "default": 50, "minimum": 1, "maximum": 500 }
                        },
                        {
                            "name": "offset",
                            "in": "query",
                            "required": false,
                            "schema": { "type": "integer", "default": 0 }
                        },
                        {
                            "name": "status",
                            "in": "query",
                            "required": false,
                            "schema": { "$ref": "#/components/schemas/ContentStatus" }
                        },
                        {
                            "name": "q",
                            "in": "query",
                            "required": false,
                            "description": "Search words: a case-insensitive (ASCII) partial match on the title and the slug, and on the `excerpt` field when the schema has one. Only the first 100 characters are used",
                            "schema": { "type": "string", "maxLength": 100 }
                        },
                        {
                            "name": "category",
                            "in": "query",
                            "required": false,
                            "description": "A category id, or `none` for uncategorized. Only for schemas with a `category_id` field (400 otherwise)",
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "tag",
                            "in": "query",
                            "required": false,
                            "description": "A tag slug or id",
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "view",
                            "in": "query",
                            "required": false,
                            "description": "`summary` returns ContentSummary items (no blocks and no rendered HTML, with an `excerpt`), which is cheaper to list. `full` (the default) returns the whole record",
                            "schema": { "type": "string", "enum": ["full", "summary"], "default": "full" }
                        },
                        {
                            "name": "cursor_created_at",
                            "in": "query",
                            "required": false,
                            "description": "Keyset pagination cursor: created_at timestamp of the last record from the previous page. Must be used with cursor_id",
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "cursor_id",
                            "in": "query",
                            "required": false,
                            "description": "Keyset pagination cursor: id of the last record from the previous page. Must be used with cursor_created_at",
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "locale",
                            "in": "query",
                            "required": false,
                            "description": "Language to list (only with `[i18n].locales`). Omitted: source items only. A locale code: that language's translations. `*`: sources and translations",
                            "schema": { "type": "string" }
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "One page of content records (newest first) and the number of matching records",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "required": ["contents", "total", "limit", "offset"],
                                        "properties": {
                                            "contents": {
                                                "type": "array",
                                                "items": {
                                                    "oneOf": [
                                                        { "$ref": "#/components/schemas/BaseContentItem" },
                                                        { "$ref": "#/components/schemas/ContentSummary" }
                                                    ]
                                                }
                                            },
                                            "total": { "type": "integer", "description": "The number of records matching the filters" },
                                            "limit": { "type": "integer" },
                                            "offset": { "type": "integer" },
                                            "next_cursor_created_at": { "type": "string", "nullable": true },
                                            "next_cursor_id": { "type": "string", "nullable": true }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                "post": {
                    "tags": ["Contents"],
                    "summary": "Create new content",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/CreateContentPayload" }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "Content successfully created",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/BaseContentItem" }
                                }
                            }
                        },
                        "400": { "description": "Invalid payload, validation failed or an on-before-save plugin hook failed" },
                        "404": { "description": "Schema content_type not registered" },
                        "409": { "description": "Another item of this content type already uses the slug" },
                        "422": { "description": "Rejected by an on-before-save plugin hook, or a JSON body that does not match the request type" }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/i18n".to_string(),
            json!({
                "get": {
                    "tags": ["Contents"],
                    "summary": "Languages of the site",
                    "description": "`enabled` is false (and the languages are empty) unless `[i18n].locales` is set",
                    "responses": {
                        "200": {
                            "description": "The default language and the languages to translate into",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "required": ["enabled", "default_locale", "locales", "auto_translate"],
                                        "properties": {
                                            "enabled": { "type": "boolean" },
                                            "default_locale": { "type": "string" },
                                            "locales": { "type": "array", "items": { "type": "string" } },
                                            "auto_translate": { "type": "boolean", "description": "A translation provider is set (`[i18n.translation].provider`), so `POST .../translate` works" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/contents/{content_type}/{slug}/translations".to_string(),
            json!({
                "get": {
                    "tags": ["Contents"],
                    "summary": "List the translations of a source item",
                    "description": "Empty unless `[i18n].locales` is set",
                    "parameters": [
                        { "name": "content_type", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "slug", "in": "path", "required": true, "schema": { "type": "string" }, "description": "The slug or the id of the source item" }
                    ],
                    "responses": {
                        "200": {
                            "description": "Translations, ordered by locale",
                            "content": {
                                "application/json": {
                                    "schema": { "type": "array", "items": { "$ref": "#/components/schemas/ContentSummary" } }
                                }
                            }
                        },
                        "400": { "description": "The item is itself a translation" },
                        "404": { "description": "Schema or content not found" }
                    }
                },
                "post": {
                    "tags": ["Contents"],
                    "summary": "Create a translation of a source item",
                    "description": "Creates a draft copied from the source. Fields that are not `translatable` always follow the source",
                    "parameters": [
                        { "name": "content_type", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "slug", "in": "path", "required": true, "schema": { "type": "string" }, "description": "The slug or the id of the source item" }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/CreateTranslationPayload" }
                            }
                        }
                    },
                    "responses": {
                        "201": {
                            "description": "Translation created as a draft",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/BaseContentItem" }
                                }
                            }
                        },
                        "400": { "description": "Multilingual support is off, an unknown locale or the default locale, a non-translatable field, or a translation of a translation" },
                        "404": { "description": "Schema or content not found" },
                        "409": { "description": "The locale already has a translation, or the slug is used in that language" }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/contents/{content_type}/{slug}/translate".to_string(),
            json!({
                "get": {
                    "tags": ["Contents"],
                    "summary": "List the pending and failed automatic translations of a source item",
                    "description": "Finished jobs are not kept: the result is the translation itself",
                    "parameters": [
                        { "name": "content_type", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "slug", "in": "path", "required": true, "schema": { "type": "string" }, "description": "The slug or the id of the source item" }
                    ],
                    "responses": {
                        "200": {
                            "description": "Jobs ordered by locale",
                            "content": {
                                "application/json": {
                                    "schema": { "type": "array", "items": { "type": "object", "properties": {
                                        "locale": { "type": "string" },
                                        "status": { "type": "string", "enum": ["pending", "failed"] },
                                        "attempts": { "type": "integer" },
                                        "last_error": { "type": ["string", "null"] },
                                        "updated_at": { "type": "string" }
                                    } } }
                                }
                            }
                        },
                        "404": { "description": "Schema or content not found" }
                    }
                },
                "post": {
                    "tags": ["Contents"],
                    "summary": "Ask for the automatic translation of a source item",
                    "description": "Queues a job per language and answers at once; a worker translates with the `[i18n.translation].provider` plugin and saves the translation (a draft, or published with `publish = \"auto\"` when it is safe). Asking again restarts a waiting or failed job",
                    "parameters": [
                        { "name": "content_type", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "slug", "in": "path", "required": true, "schema": { "type": "string" }, "description": "The slug or the id of the source item" }
                    ],
                    "requestBody": {
                        "required": false,
                        "content": {
                            "application/json": {
                                "schema": { "type": "object", "properties": {
                                    "locales": { "type": "array", "items": { "type": "string" }, "description": "Languages to translate into. Omitted: every language but the default" }
                                } }
                            }
                        }
                    },
                    "responses": {
                        "202": { "description": "Queued. The jobs of the item" },
                        "400": { "description": "An unknown language, or the item is itself a translation" },
                        "404": { "description": "Schema or content not found" },
                        "409": { "description": "Automatic translation is not configured" }
                    }
                }
            }),
        );

        paths.insert(
            "/api/v1/contents/{content_type}/{slug}".to_string(),
            json!({
                "get": {
                    "tags": ["Contents"],
                    "summary": "Get content by slug",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "slug",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "locale",
                            "in": "query",
                            "required": false,
                            "description": "A locale code: look the slug up in that language's translations (an id works without it)",
                            "schema": { "type": "string" }
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Content record details",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/BaseContentItem" }
                                }
                            }
                        },
                        "404": { "description": "Content not found" }
                    }
                },
                "put": {
                    "tags": ["Contents"],
                    "summary": "Update content by slug or id",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "slug",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" },
                            "description": "The slug or the id of the content"
                        }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/CreateContentPayload" }
                            }
                        }
                    },
                    "responses": {
                        "200": {
                            "description": "Content successfully updated",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/BaseContentItem" }
                                }
                            }
                        },
                        "400": { "description": "Invalid payload, validation failed or an on-before-save plugin hook failed" },
                        "404": { "description": "Schema or content not found" },
                        "409": { "description": "Another item of this content type already uses the slug" },
                        "422": { "description": "Rejected by an on-before-save plugin hook, or a JSON body that does not match the request type" }
                    }
                },
                "delete": {
                    "tags": ["Contents"],
                    "summary": "Delete content by slug or id",
                    "parameters": [
                        {
                            "name": "content_type",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" }
                        },
                        {
                            "name": "slug",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string" },
                            "description": "The slug or the id of the content"
                        }
                    ],
                    "responses": {
                        "204": { "description": "Content deleted" },
                        "404": { "description": "Schema or content not found" }
                    }
                }
            }),
        );

        // 2. Component Schemas
        let mut component_schemas = Map::new();

        component_schemas.insert(
            "ContentStatus".to_string(),
            json!({
                "type": "string",
                "enum": ["draft", "pending", "scheduled", "published", "archived"]
            }),
        );

        component_schemas.insert(
            "BlockNode".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "example": "core/heading" },
                    "attributes": {
                        "type": "object",
                        "additionalProperties": true
                    },
                    "children": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/BlockNode" }
                    },
                    "text": { "type": "string" }
                },
                "required": ["name"]
            }),
        );

        component_schemas.insert(
            "FieldDefinition".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "type": {
                        "type": "string",
                        "enum": ["string", "text", "integer", "boolean", "timestamp", "relation", "jsonb"]
                    },
                    "required": { "type": "boolean" },
                    "nullable": { "type": "boolean" },
                    "unique": { "type": "boolean" },
                    "index": { "type": "boolean" },
                    "max_length": { "type": "integer", "nullable": true },
                    "target": { "type": "string", "nullable": true },
                    "indexed_paths": {
                        "type": "array",
                        "items": { "type": "string" }
                    },
                    "public": { "type": "boolean" },
                    "translatable": { "type": "boolean" }
                },
                "required": ["name", "type"]
            }),
        );

        component_schemas.insert(
            "SchemaDefinition".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "content_type": { "type": "string" },
                    "label": { "type": "string" },
                    "description": { "type": "string", "nullable": true },
                    "fields": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/FieldDefinition" }
                    },
                    "public_path": {
                        "type": "string",
                        "nullable": true,
                        "description": "URL prefix of the public pages, e.g. \"/news\" serves /news/{slug}. Default: /articles for article, none for other types"
                    }
                },
                "required": ["content_type", "label", "fields"]
            }),
        );

        component_schemas.insert(
            "ResolvedRelation".to_string(),
            json!({
                "type": "object",
                "description": "Content a relation field points to",
                "properties": {
                    "id": { "type": "string" },
                    "content_type": { "type": "string" },
                    "title": { "type": "string" },
                    "slug": { "type": "string" }
                },
                "required": ["id", "content_type", "title", "slug"]
            }),
        );

        component_schemas.insert(
            "BaseContentItem".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "content_type": { "type": "string" },
                    "title": { "type": "string" },
                    "slug": { "type": "string" },
                    "status": { "$ref": "#/components/schemas/ContentStatus" },
                    "blocks": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/BlockNode" }
                    },
                    "rendered_html": { "type": "string" },
                    "author_id": { "type": "string", "nullable": true },
                    "published_at": { "type": "string", "format": "date-time", "nullable": true },
                    "unpublish_at": { "type": "string", "format": "date-time", "nullable": true },
                    "created_at": { "type": "string", "format": "date-time" },
                    "updated_at": { "type": "string", "format": "date-time" },
                    "comments_open": { "type": "boolean", "description": "Whether the content accepts comments (only with comments enabled)" },
                    "locale": { "type": "string", "description": "Language of the item (only with `[i18n].locales`; a source item has `default_locale`)" },
                    "source_id": { "type": "string", "description": "For a translation, the id of its source item" },
                    "outdated": { "type": "boolean", "description": "For a translation: whether the source changed after it was translated (single-item responses only)" },
                    "fields": { "type": "object", "description": "The schema's custom fields (a type's own `{Type}Content` has the exact shape)", "additionalProperties": true },
                    "relations": {
                        "type": "object",
                        "description": "Resolved relations by field name",
                        "additionalProperties": { "$ref": "#/components/schemas/ResolvedRelation" }
                    }
                },
                "required": ["id", "content_type", "title", "slug", "status", "blocks", "rendered_html", "created_at", "updated_at"]
            }),
        );

        component_schemas.insert(
            "CreateTranslationPayload".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "locale": { "type": "string", "description": "Target language: one of `[i18n].locales` other than `default_locale`" },
                    "title": { "type": "string", "description": "Defaults to the source title" },
                    "slug": { "type": "string", "description": "Defaults to the source slug" },
                    "blocks": {
                        "type": "array",
                        "description": "Defaults to the source body",
                        "items": { "$ref": "#/components/schemas/BlockNode" }
                    },
                    "fields": { "type": "object", "description": "Values of `translatable` fields (others are refused)", "additionalProperties": true }
                },
                "required": ["locale"]
            }),
        );

        component_schemas.insert(
            "ContentSummary".to_string(),
            json!({
                "type": "object",
                "description": "A content record in a list with `view=summary`: no blocks and no rendered HTML",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "content_type": { "type": "string" },
                    "title": { "type": "string" },
                    "slug": { "type": "string" },
                    "status": { "$ref": "#/components/schemas/ContentStatus" },
                    "excerpt": { "type": "string", "description": "The `excerpt` field, or the start of the first paragraph" },
                    "author_id": { "type": "string", "nullable": true },
                    "published_at": { "type": "string", "format": "date-time", "nullable": true },
                    "unpublish_at": { "type": "string", "format": "date-time", "nullable": true },
                    "created_at": { "type": "string", "format": "date-time" },
                    "updated_at": { "type": "string", "format": "date-time" },
                    "fields": { "type": "object", "description": "The schema's custom fields", "additionalProperties": true },
                    "relations": {
                        "type": "object",
                        "description": "Resolved relations by field name",
                        "additionalProperties": { "$ref": "#/components/schemas/ResolvedRelation" }
                    },
                    "locale": { "type": "string", "description": "Language of the item (only with `[i18n].locales`)" },
                    "source_id": { "type": "string", "description": "For a translation, the id of its source item" },
                    "translations": {
                        "type": "array",
                        "description": "A source item of a list with `[i18n].locales`: the state of each translation (languages without a translation are left out)",
                        "items": {
                            "type": "object",
                            "required": ["locale", "status", "outdated"],
                            "properties": {
                                "locale": { "type": "string" },
                                "status": { "type": "string" },
                                "outdated": { "type": "boolean", "description": "The source changed after it was translated" }
                            }
                        }
                    }
                },
                "required": ["id", "content_type", "title", "slug", "status", "excerpt", "created_at", "updated_at"]
            }),
        );

        component_schemas.insert(
            "CreateContentPayload".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "slug": { "type": "string" },
                    "status": { "$ref": "#/components/schemas/ContentStatus" },
                    "blocks": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/BlockNode" }
                    },
                    "author_id": { "type": "string", "nullable": true },
                    "published_at": { "type": "string", "format": "date-time", "nullable": true },
                    "unpublish_at": { "type": "string", "format": "date-time", "nullable": true },
                    "publish": { "type": "boolean", "default": false, "description": "Update the public snapshot to the saved working version" },
                    "review_note": { "type": "string", "maxLength": 2000, "nullable": true, "description": "Why the content is sent for review, approved or returned. Kept in the version history, the audit log and the notification, not on the content" },
                    "fields": {
                        "type": "object",
                        "description": "The schema's custom fields, e.g. `{\"excerpt\": \"...\"}` (the same shape as `fields` of a response). A field the schema does not have is not saved",
                        "additionalProperties": true
                    }
                },
                "required": ["title", "slug"],
                "additionalProperties": false
            }),
        );

        // 3. Dynamic schema-specific components
        for schema in schemas {
            let pascal = to_pascal_case(&schema.content_type);
            let mut props = Map::new();
            let mut required_fields = Vec::new();

            for field in &schema.fields {
                if crate::definition::is_standard_column(&field.name) {
                    continue;
                }
                let prop_schema = Self::field_to_openapi_property(field);
                props.insert(field.name.clone(), prop_schema);

                if field.required && !field.nullable {
                    required_fields.push(json!(field.name));
                }
            }

            component_schemas.insert(
                format!("{}Fields", pascal),
                json!({
                    "type": "object",
                    "description": format!("Custom fields of {} (`fields` of a response and of a write request)", schema.label),
                    "properties": props,
                    "required": required_fields
                }),
            );
            component_schemas.insert(
                format!("{}Content", pascal),
                json!({
                    "type": "object",
                    "description": format!("Content model for {}", schema.label),
                    "allOf": [
                        { "$ref": "#/components/schemas/BaseContentItem" },
                        {
                            "type": "object",
                            "properties": {
                                "fields": { "$ref": format!("#/components/schemas/{}Fields", pascal) }
                            }
                        }
                    ]
                }),
            );
        }

        // Return complete root OpenAPI Object
        json!({
            "openapi": "3.1.0",
            "info": {
                "title": "AegisCMS REST API",
                "version": "1.0.0",
                "description": "Zero-Trust Extensible Content Management System REST API specification."
            },
            "paths": paths,
            "components": {
                "schemas": component_schemas
            }
        })
    }

    /// Generate OpenAPI specification as a formatted JSON string.
    pub fn generate_json(schemas: &[SchemaDefinition]) -> String {
        serde_json::to_string_pretty(&Self::generate_value(schemas))
            .unwrap_or_else(|_| "{}".to_string())
    }

    /// A schema field as an OpenAPI property (also used by the public delivery API spec)
    pub fn field_to_openapi_property(field: &FieldDefinition) -> Value {
        let mut obj = Map::new();

        match &field.field_type {
            FieldType::String => {
                obj.insert("type".to_string(), json!("string"));
                if let Some(max) = field.max_length {
                    obj.insert("maxLength".to_string(), json!(max));
                }
            }
            FieldType::Text => {
                obj.insert("type".to_string(), json!("string"));
            }
            FieldType::Integer => {
                obj.insert("type".to_string(), json!("integer"));
            }
            FieldType::Boolean => {
                obj.insert("type".to_string(), json!("boolean"));
            }
            FieldType::Timestamp => {
                obj.insert("type".to_string(), json!("string"));
                obj.insert("format".to_string(), json!("date-time"));
            }
            FieldType::Relation => {
                obj.insert("type".to_string(), json!("string"));
                if let Some(target) = &field.target {
                    obj.insert(
                        "description".to_string(),
                        json!(format!("Foreign key relation to {}", target)),
                    );
                }
            }
            FieldType::Jsonb => {
                obj.insert("type".to_string(), json!("object"));
                obj.insert("additionalProperties".to_string(), json!(true));
            }
        }

        if field.nullable {
            obj.insert("nullable".to_string(), json!(true));
        }

        Value::Object(obj)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{FieldDefinition, FieldType, SchemaDefinition};

    #[test]
    fn test_generate_openapi() {
        let schema = SchemaDefinition {
            public_path: None,
            content_type: "article".to_string(),
            label: "技術記事".to_string(),
            description: Some("技術ブログ".to_string()),
            fields: vec![
                FieldDefinition {
                    name: "title".to_string(),
                    field_type: FieldType::String,
                    required: true,
                    nullable: false,
                    unique: false,
                    index: true,
                    max_length: Some(255),
                    target: None,
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
                FieldDefinition {
                    name: "published_at".to_string(),
                    field_type: FieldType::Timestamp,
                    required: false,
                    nullable: true,
                    unique: false,
                    index: true,
                    max_length: None,
                    target: None,
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
            ],
        };

        let val = OpenApiGenerator::generate_value(&[schema]);
        assert_eq!(val["openapi"], "3.1.0");
        assert!(val["paths"]["/api/v1/health"].is_object());
        let list_params = val["paths"]["/api/v1/contents/{content_type}"]["get"]["parameters"]
            .as_array()
            .unwrap();
        for name in [
            "limit",
            "offset",
            "status",
            "q",
            "category",
            "tag",
            "view",
            "cursor_created_at",
            "cursor_id",
            "locale",
        ] {
            assert!(list_params.iter().any(|p| p["name"] == name), "{}", name);
        }
        let schemas_resp = &val["paths"]["/api/v1/schemas"]["get"]["responses"]["200"]["content"]
            ["application/json"]["schema"];
        assert!(schemas_resp["properties"]["schemas"].is_object());
        assert!(schemas_resp["properties"]["total"].is_object());
        let item_path = &val["paths"]["/api/v1/contents/{content_type}/{slug}"];
        assert!(item_path["put"].is_object());
        assert!(item_path["delete"].is_object());

        fn collect_refs(value: &Value, out: &mut Vec<String>) {
            match value {
                Value::Object(map) => {
                    for (key, v) in map {
                        if key == "$ref" {
                            out.push(v.as_str().unwrap().to_string());
                        } else {
                            collect_refs(v, out);
                        }
                    }
                }
                Value::Array(items) => items.iter().for_each(|v| collect_refs(v, out)),
                _ => {}
            }
        }
        let mut refs = Vec::new();
        collect_refs(&val, &mut refs);
        assert!(!refs.is_empty());
        for reference in refs {
            let name = reference
                .strip_prefix("#/components/schemas/")
                .expect("unexpected $ref prefix");
            assert!(
                val["components"]["schemas"].get(name).is_some(),
                "{reference} is missing"
            );
        }
        assert!(val["components"]["schemas"]["ContentSummary"].is_object());
        assert!(val["components"]["schemas"]["ArticleContent"].is_object());
        // カスタムフィールドは `fields` の中。書き込みもトップレベルには置けない
        assert!(val["components"]["schemas"]["ArticleFields"].is_object());
        assert!(val["components"]["schemas"]["ResolvedRelation"].is_object());
        let create = &val["components"]["schemas"]["CreateContentPayload"];
        assert!(create["properties"]["fields"].is_object());
        assert_eq!(create["additionalProperties"], false);
        assert!(
            val["components"]["schemas"]["BaseContentItem"]["properties"]["fields"].is_object()
        );
        assert!(val["components"]["schemas"]["BlockNode"].is_object());

        let json_str = OpenApiGenerator::generate_json(&[]);
        assert!(json_str.contains("AegisCMS REST API"));
    }
}
