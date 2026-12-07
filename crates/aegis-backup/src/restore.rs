use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use aegis_core::{guess_content_type, AegisError, Result, StorageBackend};
use aegis_db::{
    CommentRecord, ContactMessageRecord, ContentPublicationChange, ContentTagRecord,
    DatabaseAdapter, ForumCategoryRecord, ForumPostRecord, ForumReportRecord, MemberRecord,
    OrderRecord, ProductVariantRecord, ReviewRecord, TagRecord, UserIdentityRecord, UserRecord,
};
use aegis_schema::{is_standard_column, FieldType, SchemaDefinition};
use serde::de::DeserializeOwned;

use crate::dump::{ContentBundle, ForumThreadBundle};
use crate::manifest::{
    is_safe_relative_path, sha256_hex, BackupManifest, FORMAT_VERSION, MANIFEST_FILE_NAME,
};

mod preflight;

use preflight::{check_database, check_storage, Problems};

/// Options controlling how a backup archive is restored.
#[derive(Debug, Clone)]
pub struct RestoreOptions {
    /// Restore database tables (`_aegis_*` and `content_*`).
    pub include_database: bool,
    /// Restore uploaded objects into [`StorageBackend`].
    pub include_storage: bool,
    /// Overwrite existing database records and storage objects when IDs/keys collide.
    /// When `false`, colliding records return a validation error so existing data is not
    /// overwritten accidentally.
    pub overwrite: bool,
}

impl Default for RestoreOptions {
    fn default() -> Self {
        Self {
            include_database: true,
            include_storage: true,
            overwrite: false,
        }
    }
}

/// Summary of a completed backup restore operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    pub manifest: Option<BackupManifest>,
    pub tables_restored: usize,
    pub records_restored: u64,
    pub storage_files_restored: usize,
    pub storage_bytes_restored: u64,
    /// Data that could not be restored as it was and was dropped instead (the restore still
    /// succeeds). E.g. a custom field of a content type that the current schema no longer has
    pub warnings: Vec<String>,
}

/// Inspect and verify the integrity of a backup archive on disk without modifying the database or storage.
pub fn verify_backup_file(input_path: &Path) -> Result<BackupManifest> {
    let file = std::fs::File::open(input_path).map_err(|e| {
        AegisError::Validation(format!(
            "Failed to open backup file '{}': {}",
            input_path.display(),
            e
        ))
    })?;
    verify_backup_reader(file)
}

/// Inspect and verify the integrity of a backup archive from any seekable reader.
pub fn verify_backup_reader<R: Read + Seek>(reader: R) -> Result<BackupManifest> {
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| AegisError::Validation(format!("Invalid backup ZIP archive: {}", e)))?;
    let manifest = read_and_validate_manifest(&mut archive)?;
    verify_archive_checksums(&mut archive, &manifest)?;
    Ok(manifest)
}

/// Restore a backup archive from a file on disk.
pub async fn restore_from_file(
    db: &Arc<dyn DatabaseAdapter>,
    storage: &Arc<dyn StorageBackend>,
    schemas: &HashMap<String, SchemaDefinition>,
    options: &RestoreOptions,
    input_path: &Path,
) -> Result<RestoreSummary> {
    let file = std::fs::File::open(input_path).map_err(|e| {
        AegisError::Validation(format!(
            "Failed to open backup file '{}': {}",
            input_path.display(),
            e
        ))
    })?;
    restore_from_reader(db, storage, schemas, options, file).await
}

/// Restore a backup archive from any seekable reader.
///
/// Before any record or file is written, the archive's SHA-256 digests are verified and the whole
/// archive is checked against the destination (collisions, unique values and the constraints of the
/// content tables); a problem found there stops the restore with nothing written. Only the additive
/// schema migration runs before the check.
///
/// The restore is not one transaction: if the database or storage fails while writing, what was
/// written before stays, and the error says where it stopped and how to recover.
pub async fn restore_from_reader<R: Read + Seek>(
    db: &Arc<dyn DatabaseAdapter>,
    storage: &Arc<dyn StorageBackend>,
    schemas: &HashMap<String, SchemaDefinition>,
    options: &RestoreOptions,
    reader: R,
) -> Result<RestoreSummary> {
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| AegisError::Validation(format!("Invalid backup ZIP archive: {}", e)))?;

    let manifest = read_and_validate_manifest(&mut archive)?;
    verify_archive_checksums(&mut archive, &manifest)?;

    let mut summary = RestoreSummary {
        manifest: Some(manifest.clone()),
        ..Default::default()
    };

    let restore_database = options.include_database && manifest.database.included;
    let restore_storage = options.include_storage && manifest.storage.included;

    let mut problems = Problems::default();
    if restore_database {
        db.run_migrations(schemas).await?;
        check_database(&mut archive, &manifest, db, schemas, options, &mut problems).await?;
    }
    if restore_storage {
        check_storage(&manifest, storage, options, &mut problems).await?;
    }
    problems.into_result()?;

    let mut current = String::new();
    let mut applied = Ok(());
    if restore_database {
        applied = restore_database_section(
            &mut archive,
            &manifest,
            db,
            schemas,
            options,
            &mut summary,
            &mut current,
        )
        .await;
    }
    if applied.is_ok() && restore_storage {
        applied = restore_storage_section(
            &mut archive,
            &manifest,
            storage,
            options,
            &mut summary,
            &mut current,
        )
        .await;
    }

    match applied {
        Ok(()) => Ok(summary),
        Err(cause) => Err(partial_restore_error(&current, &summary, cause)),
    }
}

fn partial_restore_error(current: &str, summary: &RestoreSummary, cause: AegisError) -> AegisError {
    AegisError::Internal(format!(
        "Restore failed partway while restoring {current} ({} record(s) and {} storage file(s) \
         were already written): {cause}\n\
         The destination now holds only part of the backup, so do not run the site on it as it is. \
         Fix the cause, then either delete a destination that was empty before and restore again, \
         or run the same restore again with the overwrite option",
        summary.records_restored, summary.storage_files_restored
    ))
}

fn read_and_validate_manifest<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<BackupManifest> {
    let bytes = read_zip_entry_bytes(archive, MANIFEST_FILE_NAME)?;
    let manifest: BackupManifest = serde_json::from_slice(&bytes)
        .map_err(|e| AegisError::Validation(format!("Invalid manifest.json: {}", e)))?;

    if manifest.format_version != FORMAT_VERSION {
        return Err(AegisError::Validation(format!(
            "Unsupported backup format_version {} (expected {})",
            manifest.format_version, FORMAT_VERSION
        )));
    }

    Ok(manifest)
}

fn verify_archive_checksums<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    manifest: &BackupManifest,
) -> Result<()> {
    for table in &manifest.database.tables {
        if !is_safe_relative_path(&table.path) {
            return Err(AegisError::Validation(format!(
                "Unsafe path in database manifest: '{}'",
                table.path
            )));
        }
        let bytes = read_zip_entry_bytes(archive, &table.path)?;
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != table.sha256 {
            return Err(AegisError::Validation(format!(
                "Checksum mismatch for '{}': expected {}, got {}",
                table.path, table.sha256, actual_sha
            )));
        }
    }

    for file in &manifest.storage.files {
        if !is_safe_relative_path(&file.key) || !is_safe_relative_path(&file.path) {
            return Err(AegisError::Validation(format!(
                "Unsafe path in storage manifest: '{}' ('{}')",
                file.key, file.path
            )));
        }
        let bytes = read_zip_entry_bytes(archive, &file.path)?;
        if bytes.len() as u64 != file.size_bytes {
            return Err(AegisError::Validation(format!(
                "Size mismatch for '{}': expected {} bytes, got {}",
                file.path,
                file.size_bytes,
                bytes.len()
            )));
        }
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != file.sha256 {
            return Err(AegisError::Validation(format!(
                "Checksum mismatch for '{}': expected {}, got {}",
                file.path, file.sha256, actual_sha
            )));
        }
    }

    Ok(())
}

async fn restore_database_section<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    manifest: &BackupManifest,
    db: &Arc<dyn DatabaseAdapter>,
    schemas: &HashMap<String, SchemaDefinition>,
    options: &RestoreOptions,
    summary: &mut RestoreSummary,
    current: &mut String,
) -> Result<()> {
    let has_path = |p: &str| manifest.database.tables.iter().any(|t| t.path == p);

    *current = "settings".to_string();
    // 1. Settings (_aegis_settings)
    if has_path("database/settings.json") {
        let settings: BTreeMap<String, String> =
            read_json_entry(archive, "database/settings.json")?;
        let existing = if !options.overwrite {
            db.list_settings().await?
        } else {
            HashMap::new()
        };
        for (name, value) in &settings {
            if !options.overwrite && existing.contains_key(name) {
                return Err(AegisError::Validation(format!(
                    "Setting '{}' already exists (use overwrite option to replace)",
                    name
                )));
            }
            db.set_setting(name, value).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "users".to_string();
    // 2. Users (_aegis_users)
    if has_path("database/users.json") {
        let users: Vec<UserRecord> = read_json_entry(archive, "database/users.json")?;
        for user in &users {
            if let Some(existing) = db.get_user_by_username(&user.username).await? {
                if options.overwrite {
                    db.delete_user(&existing).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "User '{}' already exists (use overwrite option to replace)",
                        user.username
                    )));
                }
            }
            db.insert_user(user).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "identity links".to_string();
    // 3. Identity links (_aegis_user_identities)
    if has_path("database/identities.json") {
        let links: Vec<UserIdentityRecord> = read_json_entry(archive, "database/identities.json")?;
        for link in &links {
            if db
                .get_identity_link(&link.provider, &link.subject)
                .await?
                .is_none()
            {
                db.insert_identity_link(&link.provider, &link.subject, &link.username)
                    .await?;
                summary.records_restored += 1;
            } else if !options.overwrite {
                return Err(AegisError::Validation(format!(
                    "Identity link '{}:{}' already exists",
                    link.provider, link.subject
                )));
            }
        }
        summary.tables_restored += 1;
    }

    *current = "members".to_string();
    // 4. Members (_aegis_members)。古いバックアップでは `database/customers.json`（顧客アカウント）
    let members_path = if has_path("database/members.json") {
        Some("database/members.json")
    } else if has_path("database/customers.json") {
        Some("database/customers.json")
    } else {
        None
    };
    if let Some(members_path) = members_path {
        let members: Vec<MemberRecord> = read_json_entry(archive, members_path)?;
        for member in &members {
            if db.get_member_by_id(&member.id).await?.is_some() {
                if options.overwrite {
                    db.delete_member(&member.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Member '{}' already exists (use overwrite option to replace)",
                        member.id
                    )));
                }
            }
            db.insert_member(member).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "purchases".to_string();
    // 4b. Purchases (_aegis_purchases)。古いバックアップには無い
    if has_path("database/purchases.json") {
        let purchases: Vec<aegis_db::PurchaseRecord> =
            read_json_entry(archive, "database/purchases.json")?;
        for purchase in &purchases {
            if let Some(existing) = db.get_purchase_by_ref(&purchase.provider_ref).await? {
                if options.overwrite {
                    db.delete_purchase(&existing.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Purchase '{}' already exists (use overwrite option to replace)",
                        purchase.id
                    )));
                }
            }
            db.insert_purchase(purchase).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "subscriptions".to_string();
    // 4c. Subscriptions (_aegis_subscriptions)。古いバックアップには無い
    if has_path("database/subscriptions.json") {
        let subscriptions: Vec<aegis_db::SubscriptionRecord> =
            read_json_entry(archive, "database/subscriptions.json")?;
        for subscription in &subscriptions {
            if let Some(existing) = db
                .get_subscription_by_stripe_id(&subscription.stripe_subscription_id)
                .await?
            {
                if options.overwrite {
                    db.delete_subscription(&existing.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Subscription '{}' already exists (use overwrite option to replace)",
                        subscription.id
                    )));
                }
            }
            db.insert_subscription(subscription).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    // 5. Dynamic content tables + versions + publication pointers
    let mut schema_names: Vec<String> = schemas.keys().cloned().collect();
    schema_names.sort();
    for schema_name in schema_names {
        let Some(schema) = schemas.get(&schema_name) else {
            continue;
        };
        let path = format!("database/contents/{}.json", schema.content_type);
        if !has_path(&path) {
            continue;
        }
        let mut bundles: Vec<ContentBundle> = read_json_entry(archive, &path)?;
        let mut dropped = DroppedFields::default();
        for bundle in &mut bundles {
            dropped.sanitize(schema, &mut bundle.record);
        }
        summary
            .warnings
            .extend(dropped.into_warnings(&schema.content_type));
        for bundle in &bundles {
            *current = format!("content '{}/{}'", schema.content_type, bundle.record.id);
            if db.get_content(schema, &bundle.record.id).await?.is_some() {
                if options.overwrite {
                    db.delete_content(schema, &bundle.record.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Content '{}/{}' already exists (use overwrite option to replace)",
                        schema.content_type, bundle.record.id
                    )));
                }
            }

            if bundle.versions.is_empty() {
                db.insert_content(schema, &bundle.record).await?;
            } else {
                let pub_change = match bundle.published_version_index {
                    Some(idx) if idx < bundle.versions.len() => {
                        ContentPublicationChange::PublishVersion(idx)
                    }
                    _ => ContentPublicationChange::Keep,
                };
                db.insert_content_with_versions(
                    schema,
                    &bundle.record,
                    &bundle.versions,
                    pub_change,
                )
                .await?;
            }
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    // Content types in the backup that the current schemas do not define are not restored
    let known_types: Vec<&str> = schemas.values().map(|s| s.content_type.as_str()).collect();
    let mut unknown_types: Vec<&str> = manifest
        .database
        .tables
        .iter()
        .filter_map(|t| {
            t.path
                .strip_prefix("database/contents/")
                .and_then(|p| p.strip_suffix(".json"))
        })
        .filter(|content_type| !known_types.contains(content_type))
        .collect();
    unknown_types.sort_unstable();
    for content_type in unknown_types {
        let path = format!("database/contents/{}.json", content_type);
        let count = read_json_entry::<_, Vec<serde_json::Value>>(archive, &path)
            .map(|records| records.len())
            .unwrap_or(0);
        summary.warnings.push(format!(
            "Content type '{}' is not in the current schemas: skipped {} record(s)",
            content_type, count
        ));
    }

    *current = "product variants".to_string();
    // 6. Product variants (_aegis_product_variants)
    if has_path("database/variants.json") {
        let variants: Vec<ProductVariantRecord> =
            read_json_entry(archive, "database/variants.json")?;
        for variant in &variants {
            if !options.overwrite && db.get_product_variant(&variant.id).await?.is_some() {
                return Err(AegisError::Validation(format!(
                    "Product variant '{}' already exists (use overwrite option to replace)",
                    variant.id
                )));
            }
            db.upsert_product_variant(variant).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }
    if has_path("database/variant_translations.json") {
        let translations: Vec<aegis_db::VariantTranslation> =
            read_json_entry(archive, "database/variant_translations.json")?;
        for translation in &translations {
            db.upsert_variant_translation(translation).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "orders".to_string();
    // 7. Orders (_aegis_orders)
    if has_path("database/orders.json") {
        let orders: Vec<OrderRecord> = read_json_entry(archive, "database/orders.json")?;
        for order in &orders {
            if db.get_order(&order.id).await?.is_some() {
                if options.overwrite {
                    continue;
                }
                return Err(AegisError::Validation(format!(
                    "Order '{}' already exists",
                    order.id
                )));
            }
            db.create_order(order, &[])
                .await?
                .map_err(|_| AegisError::Internal("Unexpected stock check failure".to_string()))?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "comments".to_string();
    // 8. Comments (_aegis_comments)
    if has_path("database/comments.json") {
        let comments: Vec<CommentRecord> = read_json_entry(archive, "database/comments.json")?;
        for comment in &comments {
            if db.get_comment(&comment.id).await?.is_some() {
                if options.overwrite {
                    db.delete_comments(std::slice::from_ref(&comment.id))
                        .await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Comment '{}' already exists (use overwrite option to replace)",
                        comment.id
                    )));
                }
            }
            db.insert_comment(comment).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "tags".to_string();
    // 8b. Tags (_aegis_tags) and the tags on content (_aegis_content_tags)
    if has_path("database/tags.json") {
        let tags: Vec<TagRecord> = read_json_entry(archive, "database/tags.json")?;
        for tag in &tags {
            // The slug is unique: a different tag with the same slug is a conflict, not an overwrite
            if let Some(other) = db.get_tag_by_slug(&tag.slug).await? {
                if other.id != tag.id {
                    return Err(AegisError::Validation(format!(
                        "Tag slug '{}' is already used by another tag",
                        tag.slug
                    )));
                }
            }
            if db.get_tag(&tag.id).await?.is_some() {
                if options.overwrite {
                    db.update_tag(tag).await?;
                    summary.records_restored += 1;
                    continue;
                }
                return Err(AegisError::Validation(format!(
                    "Tag '{}' already exists (use overwrite option to replace)",
                    tag.id
                )));
            }
            db.insert_tag(tag).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }
    if has_path("database/content_tags.json") {
        let links: Vec<ContentTagRecord> = read_json_entry(archive, "database/content_tags.json")?;
        for link in &links {
            db.insert_content_tag(link).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }
    if has_path("database/tag_translations.json") {
        let translations: Vec<aegis_db::TagTranslation> =
            read_json_entry(archive, "database/tag_translations.json")?;
        for translation in &translations {
            db.upsert_tag_translation(translation).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "reviews".to_string();
    // 9. Reviews (_aegis_reviews)
    if has_path("database/reviews.json") {
        let reviews: Vec<ReviewRecord> = read_json_entry(archive, "database/reviews.json")?;
        for review in &reviews {
            if db.get_review(&review.id).await?.is_some() {
                if options.overwrite {
                    db.delete_reviews(std::slice::from_ref(&review.id)).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Review '{}' already exists (use overwrite option to replace)",
                        review.id
                    )));
                }
            }
            db.insert_review(review).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "forum categories".to_string();
    // 10. Forum categories, threads + posts, reports
    if has_path("database/forum_categories.json") {
        let categories = read_forum_categories(archive)?;
        for cat in &categories {
            if db.get_category(&cat.id).await?.is_some() {
                if options.overwrite {
                    db.delete_category(&cat.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Forum category '{}' already exists (use overwrite option to replace)",
                        cat.id
                    )));
                }
            }
            db.insert_category(cat).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "forum threads".to_string();
    if has_path("database/forum_threads.json") {
        let thread_bundles = read_forum_threads(archive)?;
        for bundle in &thread_bundles {
            if db.get_thread(&bundle.thread.id).await?.is_some() {
                if options.overwrite {
                    db.delete_thread(&bundle.thread.id).await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Forum thread '{}' already exists (use overwrite option to replace)",
                        bundle.thread.id
                    )));
                }
            }

            let mut posts = bundle.posts.clone();
            posts.sort_by_key(|p| p.post_number);

            if let Some((first, rest)) = posts.split_first() {
                let mut initial_thread = bundle.thread.clone();
                initial_thread.post_count = 1;
                db.insert_thread(&initial_thread, first).await?;
                for post in rest {
                    let mut p = post.clone();
                    db.insert_post(&mut p, None).await?;
                }
            } else {
                let placeholder_post = ForumPostRecord {
                    id: format!("{}-p1", bundle.thread.id),
                    thread_id: bundle.thread.id.clone(),
                    post_number: 1,
                    author_id: bundle.thread.author_id.clone(),
                    author_kind: bundle.thread.author_kind.clone(),
                    author_name: bundle.thread.author_name.clone(),
                    body: String::new(),
                    status: bundle.thread.status.clone(),
                    reply_to_post_id: None,
                    reply_to_number: None,
                    is_deleted: true,
                    ip: None,
                    user_agent: None,
                    created_at: bundle.thread.created_at.clone(),
                    updated_at: bundle.thread.updated_at.clone(),
                };
                db.insert_thread(&bundle.thread, &placeholder_post).await?;
            }
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "forum reports".to_string();
    if has_path("database/forum_reports.json") {
        let reports: Vec<ForumReportRecord> =
            read_json_entry(archive, "database/forum_reports.json")?;
        for report in &reports {
            if db.get_report(&report.id).await?.is_some() {
                if options.overwrite {
                    continue;
                }
                return Err(AegisError::Validation(format!(
                    "Forum report '{}' already exists",
                    report.id
                )));
            }
            db.insert_report(report).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "contact messages".to_string();
    // 11. Contact messages (_aegis_contact_messages)
    if has_path("database/contact_messages.json") {
        let messages: Vec<ContactMessageRecord> =
            read_json_entry(archive, "database/contact_messages.json")?;
        for msg in &messages {
            if db.get_contact_message(&msg.id).await?.is_some() {
                if options.overwrite {
                    db.delete_contact_messages(std::slice::from_ref(&msg.id))
                        .await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Contact message '{}' already exists (use overwrite option to replace)",
                        msg.id
                    )));
                }
            }
            db.insert_contact_message(msg).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "newsletter subscribers".to_string();
    // 12. Newsletter subscribers (_aegis_newsletter_subscribers). An address or a token that belongs to
    // another subscriber makes the insert fail, so a restore never hands one person's link to another
    if has_path("database/newsletter_subscribers.json") {
        let subscribers: Vec<aegis_db::NewsletterSubscriberRecord> =
            read_json_entry(archive, "database/newsletter_subscribers.json")?;
        for subscriber in &subscribers {
            if db
                .get_newsletter_subscriber(&subscriber.id)
                .await?
                .is_some()
            {
                if options.overwrite {
                    db.delete_newsletter_subscribers(std::slice::from_ref(&subscriber.id))
                        .await?;
                } else {
                    return Err(AegisError::Validation(format!(
                        "Newsletter subscriber '{}' already exists (use overwrite option to replace)",
                        subscriber.id
                    )));
                }
            }
            db.insert_newsletter_subscriber(subscriber).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    *current = "newsletter issues".to_string();
    // 13. Sent newsletter issues (_aegis_newsletter_issues): an immutable history, so one that is
    // already there is left alone
    if has_path("database/newsletter_issues.json") {
        let issues: Vec<aegis_db::NewsletterIssueRecord> =
            read_json_entry(archive, "database/newsletter_issues.json")?;
        let (existing, _) = db.list_newsletter_issues(None, 0).await?;
        let existing: std::collections::HashSet<String> =
            existing.into_iter().map(|i| i.id).collect();
        for issue in &issues {
            if existing.contains(&issue.id) {
                continue;
            }
            db.insert_newsletter_issue(issue).await?;
            summary.records_restored += 1;
        }
        summary.tables_restored += 1;
    }

    Ok(())
}

fn read_forum_categories<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<Vec<ForumCategoryRecord>> {
    // 古いバックアップでは、公開範囲は `is_private`（真偽値）だった。非公開だったカテゴリは
    // 公開にしてしまわないよう、スタッフだけが読み書きできる `staff` にする
    let raw: Vec<serde_json::Value> = read_json_entry(archive, "database/forum_categories.json")?;
    let mut categories = Vec::with_capacity(raw.len());
    for mut value in raw {
        if let Some(object) = value.as_object_mut() {
            let legacy_private = object.remove("is_private").and_then(|v| v.as_bool());
            if !object.contains_key("visibility") {
                let visibility = if legacy_private == Some(true) {
                    "staff"
                } else {
                    "public"
                };
                object.insert("visibility".to_string(), visibility.into());
            }
        }
        categories.push(serde_json::from_value(value).map_err(|e| {
            AegisError::Validation(format!("Invalid forum category in the backup: {}", e))
        })?);
    }
    Ok(categories)
}

fn read_forum_threads<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<Vec<ForumThreadBundle>> {
    let mut bundles: Vec<ForumThreadBundle> =
        read_json_entry(archive, "database/forum_threads.json")?;
    // 古いバックアップには投稿者の種類が無い。ログインして投稿した人（`author_id` がある）は、
    // そのころはスタッフ（CMS のアカウント）だけだった
    for bundle in &mut bundles {
        if bundle.thread.author_kind.is_none() && bundle.thread.author_id.is_some() {
            bundle.thread.author_kind = Some("staff".to_string());
        }
        for post in &mut bundle.posts {
            if post.author_kind.is_none() && post.author_id.is_some() {
                post.author_kind = Some("staff".to_string());
            }
        }
    }
    Ok(bundles)
}

async fn restore_storage_section<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    manifest: &BackupManifest,
    storage: &Arc<dyn StorageBackend>,
    options: &RestoreOptions,
    summary: &mut RestoreSummary,
    current: &mut String,
) -> Result<()> {
    for file in &manifest.storage.files {
        *current = format!("storage object '{}'", file.key);
        if !options.overwrite && storage.exists(&file.key).await? {
            return Err(AegisError::Validation(format!(
                "Storage object '{}' already exists (use overwrite option to replace)",
                file.key
            )));
        }
        let bytes = read_zip_entry_bytes(archive, &file.path)?;
        let content_type = guess_content_type(&file.key);
        storage.put(&file.key, &bytes, content_type).await?;
        summary.storage_files_restored += 1;
        summary.storage_bytes_restored += bytes.len() as u64;
    }
    Ok(())
}

/// Custom fields of content records that the current schema cannot take, counted per field
/// (one warning per field, not per record)
#[derive(Default)]
struct DroppedFields {
    /// (field name, reason) -> number of records
    counts: BTreeMap<(String, &'static str), u64>,
}

const NOT_IN_SCHEMA: &str = "is not a field of the current schema";
const WRONG_TYPE: &str = "has a value that does not fit the type of the field";

impl DroppedFields {
    /// Removes the custom fields of `record` that are not in `schema`, or whose value does not
    /// fit the field's type. The record then restores with those fields empty
    fn sanitize(&mut self, schema: &SchemaDefinition, record: &mut aegis_db::ContentRecord) {
        let names: Vec<String> = record.custom_fields.keys().cloned().collect();
        for name in names {
            let field = schema
                .fields
                .iter()
                .find(|f| f.name == name && !is_standard_column(&f.name));
            let reason = match field {
                None => NOT_IN_SCHEMA,
                Some(f) if !value_fits(f.field_type, &record.custom_fields[&name]) => WRONG_TYPE,
                Some(_) => continue,
            };
            record.custom_fields.remove(&name);
            *self.counts.entry((name, reason)).or_default() += 1;
        }
    }

    fn into_warnings(self, content_type: &str) -> Vec<String> {
        self.counts
            .into_iter()
            .map(|((name, reason), records)| {
                format!(
                    "Content type '{}': field '{}' {}; dropped it from {} record(s)",
                    content_type, name, reason, records
                )
            })
            .collect()
    }
}

/// Whether a JSON value from a backup can be stored in a field of `field_type`
fn value_fits(field_type: FieldType, value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (field_type, value) {
        (_, Value::Null) | (FieldType::Jsonb, _) => true,
        (FieldType::Integer, Value::Number(n)) => n.is_i64() || n.is_u64(),
        (FieldType::Integer, Value::String(text)) => text.trim().parse::<i64>().is_ok(),
        (FieldType::Boolean, Value::Bool(_)) => true,
        (FieldType::Boolean, Value::Number(n)) => matches!(n.as_i64(), Some(0 | 1)),
        (FieldType::Boolean, Value::String(text)) => {
            matches!(text.as_str(), "true" | "false" | "0" | "1")
        }
        (FieldType::Integer | FieldType::Boolean, _) => false,
        (FieldType::String | FieldType::Text | FieldType::Timestamp, Value::Array(_))
        | (FieldType::String | FieldType::Text | FieldType::Timestamp, Value::Object(_)) => false,
        _ => true,
    }
}

#[cfg(test)]
pub(crate) fn value_fits_for_test(field_type: FieldType, value: &serde_json::Value) -> bool {
    value_fits(field_type, value)
}

fn read_json_entry<R: Read + Seek, T: DeserializeOwned>(
    archive: &mut zip::ZipArchive<R>,
    path: &str,
) -> Result<T> {
    let bytes = read_zip_entry_bytes(archive, path)?;
    serde_json::from_slice(&bytes)
        .map_err(|e| AegisError::Validation(format!("Failed to parse '{}': {}", path, e)))
}

fn read_zip_entry_bytes<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    path: &str,
) -> Result<Vec<u8>> {
    let mut entry = archive.by_name(path).map_err(|e| {
        AegisError::Validation(format!("Missing entry '{}' in backup archive: {}", path, e))
    })?;
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut buf).map_err(|e| {
        AegisError::Validation(format!(
            "Failed to read entry '{}' from backup archive: {}",
            path, e
        ))
    })?;
    Ok(buf)
}
