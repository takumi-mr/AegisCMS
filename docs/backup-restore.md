[← Back to the documentation index](README.md)

**English** | [日本語](backup-restore.ja.md)

# Backup and Restore

## What Is Backed Up

`aegis-server dump` writes one ZIP file with:

- the database: content and its version history, settings, and accounts (including password hashes)
- the uploaded files

It does **not** include your configuration files, schemas, themes, or plugins. Keep those in Git. The ZIP contains accounts, so store it as a secret.

The format does not depend on the database, so you can also use a backup to move from SQLite to PostgreSQL or MySQL.

## Take a Backup

It is safe to run while the server is running.

```bash
# Binary (in the extracted folder)
./aegis-server dump --output backup.zip

# Docker: write inside the container, then copy it out
docker exec aegiscms aegis-server dump --output /app/data/backup.zip
docker cp aegiscms:/app/data/backup.zip ./backup-$(date +%F).zip
docker exec aegiscms rm /app/data/backup.zip
```

Use `--no-storage` for the database only, or `--no-database` for the uploads only.

Take a backup **before every [update](upgrade.md)**, and on a schedule (for example, daily with cron) for a live site. Keep copies on another machine.

For multi-site `deploy/` setups, see [Operations in deploy/README.md](../deploy/README.md#5-operations) for backing up a site's data volume.

## Check a Backup

```bash
./aegis-server restore --input backup.zip --verify-only
```

This checks the file's checksums without changing anything. A backup you have never verified is not a backup.

## Restore

Restore into a new, empty data folder (or a new Docker volume) when you can:

```bash
# Binary: an empty folder with the same config, schemas, themes and plugins
./aegis-server restore --input backup.zip

# Docker: a new volume that has never been started
docker run --rm -v aegis-data:/app/data -v "$PWD:/backup" \
  ghcr.io/takumi-mr/aegiscms:latest restore --input /backup/backup.zip
```

Then start the server as usual.

### The check before writing

Before it writes any record or file, `restore` compares the whole backup with the destination:

- records and files that are already there (without `--overwrite`)
- unique values that another record uses (slugs, published slugs, unique fields, email addresses, order numbers, and so on; `--overwrite` does not resolve these)
- records the content tables cannot take (a missing required value, a text longer than the column, a column type that does not fit the field in the schema)

If it finds any, it stops with `Restore stopped before writing any records or files` and lists the problems (the first 20, and how many more there are). Fix the cause and run it again. The only change made before this check is adding the tables and columns that the current schemas need.

### Restoring into a site that has already started

A server that has been started once already holds some settings, so a plain restore reports problems like `already exists (use overwrite option to replace)` and stops. This is a safety check against destroying data by mistake. If you really want to replace what is there, add `--overwrite`:

Before you overwrite, stop the server and back up what is there now:

```bash
./aegis-server dump --output before-restore.zip
./aegis-server restore --input backup.zip --overwrite
```

`--overwrite` replaces what has the same ID or key. It does not delete what the backup does not have. Orders, forum reports, and sent newsletter issues that are already there are left as they are.

### When a restore fails partway

A restore is not a single transaction. If the database or storage fails while it is writing (a lost connection, a full disk), what was written so far stays, and the error `Restore failed partway while restoring ...` says where it stopped and why. Do not run the site in that state. Remove the cause, then recover in one of these ways:

- **The destination was empty**: recreate it (data folder, volume, database) and restore again.
- **Finish the restore**: restore the same backup again with `--overwrite`. Content that had already been written gets the same versions added to its history a second time.
- **Go back to the state before**: restoring a native database backup (a copy of the SQLite file, `pg_dump`, `mysqldump`) is the reliable way, if you have one. Restoring `before-restore.zip` with `--overwrite` brings back what was overwritten, but what the failed restore newly added stays.

### When the schema changed

Custom fields are restored to the **current** schemas in the `schemas` folder, not the ones at backup time. Put the schemas you want in place **before** restoring. Fields that no longer exist in the schema are dropped, and a `Warning:` line says which. Standard fields (title, body, dates) are never dropped silently.

## Try the Restore Before You Need It

Once, restore a backup into a spare folder or volume and open it. Then you know the procedure works and how long it takes.
