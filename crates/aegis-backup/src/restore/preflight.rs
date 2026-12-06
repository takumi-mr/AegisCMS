//! Checks the whole archive against the destination before anything is written, so a collision or a
//! record the destination cannot take stops the restore up front instead of halfway through.
//!
//! The checks follow the order in which the restore writes: a value that an earlier record of the
//! archive frees (it replaces the record that holds it) is available to a later one.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};
use std::sync::Arc;

use aegis_core::{AegisError, Result, StorageBackend};
use aegis_db::{
    record_from_content_version, ColumnInfo, CommentRecord, ContactMessageRecord, ContentRecord,
    ContentTagRecord, DatabaseAdapter, MemberRecord, NewsletterIssueRecord, NewsletterListQuery,
    NewsletterSubscriberRecord, OrderListQuery, OrderRecord, ProductVariantRecord, PurchaseRecord,
    ReviewListQuery, ReviewRecord, SubscriptionRecord, TagListQuery, TagRecord, UserIdentityRecord,
    UserRecord,
};
use aegis_schema::{is_standard_column, FieldType, SchemaDefinition};

use super::{
    read_forum_categories, read_forum_threads, read_json_entry, DroppedFields, RestoreOptions,
};
use crate::dump::ContentBundle;
use crate::manifest::BackupManifest;

/// How many problems the error message lists. The rest are only counted
const SHOWN_PROBLEMS: usize = 20;
const PAGE_SIZE: u64 = 500;

#[derive(Default)]
pub(super) struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, problem: String) {
        self.0.push(problem);
    }

    fn exists(&mut self, what: &str, key: &str) {
        self.add(format!(
            "{what} '{key}' already exists (use overwrite option to replace)"
        ));
    }

    pub(super) fn into_result(self) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut message = format!(
            "Restore stopped before writing any records or files: {} problem(s)",
            self.0.len()
        );
        for problem in self.0.iter().take(SHOWN_PROBLEMS) {
            message.push_str("\n- ");
            message.push_str(problem);
        }
        if self.0.len() > SHOWN_PROBLEMS {
            message.push_str(&format!(
                "\n- ... and {} more",
                self.0.len() - SHOWN_PROBLEMS
            ));
        }
        Err(AegisError::Validation(message))
    }
}

/// The unique values of one table, and the record that holds each of them
#[derive(Default)]
struct Claims {
    holders: HashMap<String, String>,
    held: HashMap<String, Vec<String>>,
}

impl Claims {
    fn contains(&self, owner: &str) -> bool {
        self.held.contains_key(owner)
    }

    /// Records that `owner` holds `keys`. Returns the keys another record already holds
    fn claim(&mut self, owner: &str, keys: Vec<String>) -> Vec<(String, String)> {
        let mut taken = Vec::new();
        let mut mine = Vec::with_capacity(keys.len());
        for key in keys {
            match self.holders.get(&key) {
                Some(other) if other != owner => taken.push((key, other.clone())),
                _ => {
                    self.holders.insert(key.clone(), owner.to_string());
                    mine.push(key);
                }
            }
        }
        self.held.entry(owner.to_string()).or_default().extend(mine);
        taken
    }

    fn release(&mut self, owner: &str) {
        for key in self.held.remove(owner).unwrap_or_default() {
            self.holders.remove(&key);
        }
    }

    /// A record of the archive that replaces the one with the same `owner`, if any
    fn replace(&mut self, what: &str, owner: &str, keys: Vec<String>, problems: &mut Problems) {
        self.release(owner);
        for (key, other) in self.claim(owner, keys) {
            problems.add(format!(
                "{what} '{owner}': {key} is already used by {what} '{other}'"
            ));
        }
    }

    /// [`Self::replace`] for tables where an existing record is a conflict without overwrite
    fn restore(
        &mut self,
        what: &str,
        owner: &str,
        keys: Vec<String>,
        overwrite: bool,
        problems: &mut Problems,
    ) {
        if !overwrite && self.contains(owner) {
            problems.exists(what, owner);
        } else {
            self.replace(what, owner, keys, problems);
        }
    }
}

fn user_keys(user: &UserRecord) -> Vec<String> {
    let mut keys = vec![format!("id '{}'", user.id)];
    if let Some(email) = &user.email {
        keys.push(format!("email '{}'", email.to_lowercase()));
    }
    keys
}

fn member_keys(member: &MemberRecord) -> Vec<String> {
    vec![format!("email '{}'", member.email)]
}

fn subscriber_keys(subscriber: &NewsletterSubscriberRecord) -> Vec<String> {
    vec![
        format!("email '{}'", subscriber.email),
        format!("token '{}'", subscriber.token),
    ]
}

fn review_keys(review: &ReviewRecord) -> Vec<String> {
    vec![format!(
        "the review of product '{}' in order '{}'",
        review.product_id, review.order_id
    )]
}

/// Parses every database entry of the archive and compares it with what the destination holds
pub(super) async fn check_database<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    manifest: &BackupManifest,
    db: &Arc<dyn DatabaseAdapter>,
    schemas: &HashMap<String, SchemaDefinition>,
    options: &RestoreOptions,
    problems: &mut Problems,
) -> Result<()> {
    let has_path = |p: &str| manifest.database.tables.iter().any(|t| t.path == p);
    let overwrite = options.overwrite;

    if has_path("database/settings.json") {
        let settings: std::collections::BTreeMap<String, String> =
            read_json_entry(archive, "database/settings.json")?;
        if !overwrite {
            let existing = db.list_settings().await?;
            for name in settings.keys().filter(|n| existing.contains_key(*n)) {
                problems.exists("Setting", name);
            }
        }
    }

    if has_path("database/users.json") {
        let users: Vec<UserRecord> = read_json_entry(archive, "database/users.json")?;
        let mut claims = Claims::default();
        for user in db.list_users().await? {
            claims.claim(&user.username, user_keys(&user));
        }
        for user in &users {
            claims.restore("User", &user.username, user_keys(user), overwrite, problems);
        }
    }

    if has_path("database/identities.json") {
        let links: Vec<UserIdentityRecord> = read_json_entry(archive, "database/identities.json")?;
        if !overwrite {
            for link in &links {
                if db
                    .get_identity_link(&link.provider, &link.subject)
                    .await?
                    .is_some()
                {
                    problems.exists(
                        "Identity link",
                        &format!("{}:{}", link.provider, link.subject),
                    );
                }
            }
        }
    }

    let members_path = ["database/members.json", "database/customers.json"]
        .into_iter()
        .find(|p| has_path(p));
    if let Some(path) = members_path {
        let members: Vec<MemberRecord> = read_json_entry(archive, path)?;
        let mut claims = Claims::default();
        let mut offset = 0;
        loop {
            let (batch, total) = db.list_members(PAGE_SIZE, offset).await?;
            offset += batch.len() as u64;
            for member in &batch {
                claims.claim(&member.id, member_keys(member));
            }
            if batch.is_empty() || offset >= total {
                break;
            }
        }
        for member in &members {
            claims.restore(
                "Member",
                &member.id,
                member_keys(member),
                overwrite,
                problems,
            );
        }
    }

    if has_path("database/purchases.json") {
        let purchases: Vec<PurchaseRecord> = read_json_entry(archive, "database/purchases.json")?;
        let keys = |p: &PurchaseRecord| vec![format!("id '{}'", p.id)];
        let mut claims = Claims::default();
        let mut offset = 0;
        loop {
            let (batch, total) = db.list_purchases(PAGE_SIZE, offset).await?;
            offset += batch.len() as u64;
            for p in &batch {
                claims.claim(&p.provider_ref, keys(p));
            }
            if batch.is_empty() || offset >= total {
                break;
            }
        }
        for p in &purchases {
            claims.restore("Purchase", &p.provider_ref, keys(p), overwrite, problems);
        }
    }

    if has_path("database/subscriptions.json") {
        let subscriptions: Vec<SubscriptionRecord> =
            read_json_entry(archive, "database/subscriptions.json")?;
        let keys = |s: &SubscriptionRecord| vec![format!("id '{}'", s.id)];
        let mut claims = Claims::default();
        let mut offset = 0;
        loop {
            let (batch, total) = db.list_subscriptions(PAGE_SIZE, offset).await?;
            offset += batch.len() as u64;
            for s in &batch {
                claims.claim(&s.stripe_subscription_id, keys(s));
            }
            if batch.is_empty() || offset >= total {
                break;
            }
        }
        for s in &subscriptions {
            claims.restore(
                "Subscription",
                &s.stripe_subscription_id,
                keys(s),
                overwrite,
                problems,
            );
        }
    }

    let mut schema_names: Vec<&String> = schemas.keys().collect();
    schema_names.sort();
    for name in schema_names {
        let schema = &schemas[name];
        let path = format!("database/contents/{}.json", schema.content_type);
        if has_path(&path) {
            let bundles: Vec<ContentBundle> = read_json_entry(archive, &path)?;
            check_contents(db, schema, bundles, overwrite, problems).await?;
        }
    }

    if has_path("database/variants.json") {
        let variants: Vec<ProductVariantRecord> =
            read_json_entry(archive, "database/variants.json")?;
        if !overwrite {
            for variant in &variants {
                if db.get_product_variant(&variant.id).await?.is_some() {
                    problems.exists("Product variant", &variant.id);
                }
            }
        }
    }

    if has_path("database/orders.json") {
        let orders: Vec<OrderRecord> = read_json_entry(archive, "database/orders.json")?;
        let keys = |o: &OrderRecord| vec![format!("number '{}'", o.number)];
        let mut claims = Claims::default();
        let mut offset = 0;
        loop {
            let page = db
                .list_orders(&OrderListQuery {
                    status: None,
                    limit: PAGE_SIZE,
                    offset,
                })
                .await?;
            offset += page.orders.len() as u64;
            for order in &page.orders {
                claims.claim(&order.id, keys(order));
            }
            if page.orders.is_empty() || offset >= page.total {
                break;
            }
        }
        for order in &orders {
            if !claims.contains(&order.id) {
                claims.replace("Order", &order.id, keys(order), problems);
            } else if !overwrite {
                // An existing order is left as it is, even with overwrite
                problems.add(format!("Order '{}' already exists", order.id));
            }
        }
    }

    if has_path("database/comments.json") {
        let comments: Vec<CommentRecord> = read_json_entry(archive, "database/comments.json")?;
        if !overwrite {
            for comment in &comments {
                if db.get_comment(&comment.id).await?.is_some() {
                    problems.exists("Comment", &comment.id);
                }
            }
        }
    }

    if has_path("database/tags.json") {
        let tags: Vec<TagRecord> = read_json_entry(archive, "database/tags.json")?;
        let keys = |t: &TagRecord| vec![format!("slug '{}'", t.slug)];
        let mut claims = Claims::default();
        for existing in db.list_tags(&TagListQuery::default()).await?.tags {
            claims.claim(&existing.tag.id, keys(&existing.tag));
        }
        for tag in &tags {
            claims.restore("Tag", &tag.id, keys(tag), overwrite, problems);
        }
    }
    if has_path("database/content_tags.json") {
        read_json_entry::<_, Vec<ContentTagRecord>>(archive, "database/content_tags.json")?;
    }

    if has_path("database/reviews.json") {
        let reviews: Vec<ReviewRecord> = read_json_entry(archive, "database/reviews.json")?;
        let mut claims = Claims::default();
        let query = ReviewListQuery {
            limit: None,
            ..Default::default()
        };
        for review in db.list_reviews(&query).await?.reviews {
            claims.claim(&review.id, review_keys(&review));
        }
        for review in &reviews {
            claims.restore(
                "Review",
                &review.id,
                review_keys(review),
                overwrite,
                problems,
            );
        }
    }

    if has_path("database/forum_categories.json") {
        let categories = read_forum_categories(archive)?;
        let mut claims = Claims::default();
        for cat in db.list_categories().await? {
            claims.claim(&cat.id, vec![format!("slug '{}'", cat.slug)]);
        }
        for cat in &categories {
            claims.restore(
                "Forum category",
                &cat.id,
                vec![format!("slug '{}'", cat.slug)],
                overwrite,
                problems,
            );
        }
    }

    if has_path("database/forum_threads.json") {
        let bundles = read_forum_threads(archive)?;
        if !overwrite {
            for bundle in &bundles {
                if db.get_thread(&bundle.thread.id).await?.is_some() {
                    problems.exists("Forum thread", &bundle.thread.id);
                }
            }
        }
    }

    if has_path("database/forum_reports.json") {
        let reports: Vec<aegis_db::ForumReportRecord> =
            read_json_entry(archive, "database/forum_reports.json")?;
        if !overwrite {
            for report in &reports {
                if db.get_report(&report.id).await?.is_some() {
                    problems.add(format!("Forum report '{}' already exists", report.id));
                }
            }
        }
    }

    if has_path("database/contact_messages.json") {
        let messages: Vec<ContactMessageRecord> =
            read_json_entry(archive, "database/contact_messages.json")?;
        if !overwrite {
            for message in &messages {
                if db.get_contact_message(&message.id).await?.is_some() {
                    problems.exists("Contact message", &message.id);
                }
            }
        }
    }

    if has_path("database/newsletter_subscribers.json") {
        let subscribers: Vec<NewsletterSubscriberRecord> =
            read_json_entry(archive, "database/newsletter_subscribers.json")?;
        let mut claims = Claims::default();
        for s in db
            .list_newsletter_subscribers(&NewsletterListQuery::default())
            .await?
            .subscribers
        {
            claims.claim(&s.id, subscriber_keys(&s));
        }
        for s in &subscribers {
            claims.restore(
                "Newsletter subscriber",
                &s.id,
                subscriber_keys(s),
                overwrite,
                problems,
            );
        }
    }

    if has_path("database/newsletter_issues.json") {
        read_json_entry::<_, Vec<NewsletterIssueRecord>>(
            archive,
            "database/newsletter_issues.json",
        )?;
    }

    Ok(())
}

/// The value of `column` that inserting `record` writes. `None` is SQL `NULL`
/// 言語ごとに一意な値の、衝突の表示（原文は何も付けない）
fn in_language(locale: &str) -> String {
    if locale.is_empty() {
        String::new()
    } else {
        format!(" in '{locale}'")
    }
}

fn written_value(
    schema: &SchemaDefinition,
    record: &ContentRecord,
    column: &str,
) -> Option<String> {
    let standard = match column {
        "id" => Some(&record.id),
        "content_type" => Some(&record.content_type),
        "title" => Some(&record.title),
        "slug" => Some(&record.slug),
        "status" => Some(&record.status),
        "blocks_json" => Some(&record.blocks_json),
        "created_at" => Some(&record.created_at),
        "updated_at" => Some(&record.updated_at),
        "author_id" => return record.author_id.clone(),
        "published_at" => return record.published_at.clone(),
        "unpublish_at" => return record.unpublish_at.clone(),
        _ => None,
    };
    if let Some(value) = standard {
        return Some(value.clone());
    }
    let field = schema.fields.iter().find(|f| f.name == column)?;
    match record.custom_fields.get(column)? {
        serde_json::Value::Null => match field.field_type {
            FieldType::Integer | FieldType::Boolean | FieldType::Jsonb => None,
            _ => Some(String::new()),
        },
        serde_json::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// Whether a column of this database type takes the values of a field of `field_type`
fn column_takes(data_type: &str, field_type: FieldType) -> bool {
    // SQLite stores any value in any column
    if matches!(data_type, "integer" | "text") && field_type != FieldType::Jsonb {
        return true;
    }
    let is_text = data_type.contains("char") || data_type.contains("text");
    match field_type {
        FieldType::Integer => data_type.contains("int"),
        FieldType::Boolean => matches!(data_type, "boolean" | "tinyint" | "integer"),
        FieldType::Jsonb => data_type.starts_with("json") || data_type == "text",
        _ => is_text,
    }
}

/// Checks the records of one content type against the actual columns of its table and against the
/// unique values (slugs, unique fields, published slugs) of the records already there
async fn check_contents(
    db: &Arc<dyn DatabaseAdapter>,
    schema: &SchemaDefinition,
    mut bundles: Vec<ContentBundle>,
    overwrite: bool,
    problems: &mut Problems,
) -> Result<()> {
    if bundles.is_empty() {
        return Ok(());
    }
    let content_type = &schema.content_type;
    let what = format!("Content of type '{content_type}'");
    let columns = db.content_columns(schema).await?;
    let written: HashSet<&str> = schema
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .filter(|name| !is_standard_column(name))
        .collect();

    for column in &columns {
        let name = column.name.as_str();
        if is_standard_column(name) || name == "id" {
            continue;
        }
        match schema.fields.iter().find(|f| f.name == name) {
            Some(field) if !column_takes(&column.data_type, field.field_type) => {
                problems.add(format!(
                    "Content type '{content_type}': column '{name}' of the destination table is \
                     '{}', which does not fit the field type of the current schema",
                    column.data_type
                ));
            }
            None if !written.contains(name) && !column.nullable && !column.has_default => {
                problems.add(format!(
                    "Content type '{content_type}': the destination table requires column \
                     '{name}', which is not in the current schema"
                ));
            }
            _ => {}
        }
    }

    let unique_keys = |record: &ContentRecord| -> Vec<String> {
        columns
            .iter()
            // slug の一意の索引は言語の列との複合なので、単独の一意の列には出ない。slug は型と言語の中で一意
            .filter(|c| c.unique || c.name == "slug")
            .filter_map(|c| {
                written_value(schema, record, &c.name).map(|value| {
                    let language = if c.name == "slug" {
                        in_language(&record.locale)
                    } else {
                        String::new()
                    };
                    format!("{} '{}'{language}", c.name, value)
                })
            })
            .collect()
    };

    let mut records = Claims::default();
    let mut published = Claims::default();
    for record in db.list_contents(schema).await? {
        records.claim(&record.id, unique_keys(&record));
        if let Some(public) = db.get_published_content(schema, &record.id).await? {
            if public.id == record.id {
                published.claim(
                    &record.id,
                    vec![format!(
                        "published slug '{}'{}",
                        public.slug,
                        in_language(&public.locale)
                    )],
                );
            }
        }
    }

    let mut dropped = DroppedFields::default();
    for bundle in &mut bundles {
        dropped.sanitize(schema, &mut bundle.record);
        let record = &bundle.record;
        if !overwrite && records.contains(&record.id) {
            problems.exists("Content", &format!("{content_type}/{}", record.id));
            continue;
        }
        check_columns(schema, &columns, record, problems);
        records.replace(&what, &record.id, unique_keys(record), problems);

        let public_slug = if bundle.versions.is_empty() {
            (record.status == "published").then(|| (record.slug.clone(), record.locale.clone()))
        } else {
            match bundle
                .published_version_index
                .and_then(|i| bundle.versions.get(i))
            {
                Some(version) => match record_from_content_version(version) {
                    Ok(snapshot) => Some((snapshot.slug, snapshot.locale)),
                    Err(e) => {
                        problems.add(format!(
                            "Content '{content_type}/{}': the published version cannot be read: {e}",
                            record.id
                        ));
                        None
                    }
                },
                None => None,
            }
        };
        let keys = public_slug
            .map(|(slug, locale)| vec![format!("published slug '{slug}'{}", in_language(&locale))])
            .unwrap_or_default();
        published.replace(&what, &record.id, keys, problems);
    }
    Ok(())
}

/// Missing required values and texts longer than the column takes
fn check_columns(
    schema: &SchemaDefinition,
    columns: &[ColumnInfo],
    record: &ContentRecord,
    problems: &mut Problems,
) {
    let content_type = &schema.content_type;
    for column in columns {
        let name = column.name.as_str();
        let in_insert = is_standard_column(name)
            || name == "id"
            || schema.fields.iter().any(|f| f.name == name);
        if !in_insert {
            continue;
        }
        match written_value(schema, record, name) {
            None if !column.nullable => problems.add(format!(
                "Content '{content_type}/{}': required field '{name}' has no value",
                record.id
            )),
            Some(value) => {
                if let Some(max) = column.max_chars {
                    if value.chars().count() as u64 > max {
                        problems.add(format!(
                            "Content '{content_type}/{}': field '{name}' is longer than the \
                             {max} characters the destination column takes",
                            record.id
                        ));
                    }
                }
            }
            None => {}
        }
    }
}

pub(super) async fn check_storage(
    manifest: &BackupManifest,
    storage: &Arc<dyn StorageBackend>,
    options: &RestoreOptions,
    problems: &mut Problems,
) -> Result<()> {
    if options.overwrite {
        return Ok(());
    }
    for file in &manifest.storage.files {
        if storage.exists(&file.key).await? {
            problems.exists("Storage object", &file.key);
        }
    }
    Ok(())
}
