[← Back to the documentation index](README.md)

**English** | [日本語](upgrade.ja.md)

# Updating AegisCMS

## Before You Update

1. Read the release notes on [Releases](https://github.com/takumi-mr/AegisCMS/releases). A change marked **BREAKING** may need action on your side.
2. [Take a backup](backup-restore.md) and verify it.
3. Check the current version: `aegis-server --version` (or `docker exec aegiscms aegis-server --version`).

## Steps for Specific Versions

### Updating past v0.13.0: content tables are migrated

To prepare for [multilingual content](i18n.md), the first start adds language columns to the content tables and makes the unique constraint on `slug` per language. There is nothing to run.

- SQLite rebuilds the tables, so on a site with a lot of content the first start takes longer and temporarily uses more disk space.
- An updated database cannot be opened by the previous version. To go back, use the backup taken before the update.
- A custom schema with a field named `i18n_locale`, `i18n_source_id` or `i18n_source_revision` stops the server from starting. Rename the field.

### Updating to v0.13.0: the official plugins and themes come from the store

From v0.13.0, **no plugin is bundled with AegisCMS**. Every official plugin (`official-*`) is installed from the [package store](store.md) instead: `official-ads`, `official-back-to-top`, `official-blocks`, `official-charts`, `official-clarity`, `official-code-enhancer`, `official-code-lines`, `official-embeds`, `official-external-links`, `official-lightbox`, `official-link-embed`, `official-mermaid`, `official-order-notifier`, `official-page-toc`, `official-plantuml`, `official-post-navigation`, `official-reading-time`, `official-share-buttons`, `official-shop-rules`.

If you have none of them enabled, there is nothing to do. If you have any enabled, **the new version does not start** until they are installed again (the log says `Plugin '…' is enabled in [plugins].enabled but not installed`). Their settings are kept. Before updating:

1. Note which of them are enabled, and disable them (Admin Studio › Plugins, or remove them from `[plugins].enabled`).
2. Update as described below. Use the new shipped configuration for `[paths]` (or set `plugins_dir = "data/plugins"` and `bundled_plugins_dir = "plugins"` yourself, [configuration 2.5](configuration.md#25-paths--directories)), so that what you install stays across updates.
3. Install them again from the **Store** tab of Admin Studio › Plugins. The store is on unless your configuration has `[store]` `enabled = false` ([configuration 2.28](configuration.md#228-store--package-store)). You can also use `POST /api/v1/store/install` (`{"catalog": "official", "kind": "plugin", "id": "official-charts"}`, [configuration 2.28](configuration.md#228-store--package-store)), or download the ZIP from [the store's Releases](https://github.com/takumi-mr/AegisCMS-Store/releases) and upload it on the same tab.
4. Enable them again.

**Themes** too: only `default` and `wordpress-classic` (the starter of the WordPress theme import) are bundled. `app-shell`, `cyber-neon`, `emerald-luxury`, `minimal-editorial`, `roastery` and `trailhead` are installed from the Store tab of Admin Studio › Themes. A site whose active theme is one of them keeps starting, but shows the built-in look until the theme is installed; installing it brings the theme back at once (the active theme setting is kept). They now keep their text in `locales/`; the store's 1.1.0 versions have it.

The shipped `config/default.toml` also **no longer enables any plugin** (it used to enable `official-code-enhancer`, `official-mermaid` and `official-plantuml`). A site that runs with the shipped file loses code highlighting and diagrams until it installs and enables them from the Store tab, where they are listed as recommended. A site that copied the old `[plugins]` section still lists them, so it follows the steps above.

## Update

Database changes are applied by themselves the first time the new version starts. You do not run a migration step, and updating from an older version straight to the latest is fine.

### Docker

```bash
docker pull ghcr.io/takumi-mr/aegiscms:latest
docker stop aegiscms && docker rm aegiscms
docker run -d --name aegiscms -p 8080:8080 -v aegis-data:/app/data ghcr.io/takumi-mr/aegiscms:latest
```

Use the same volume (`-v`) and the same options as before. Your data stays in the volume. Plugins and themes installed from Admin Studio or the store stay there too (`/app/data/plugins`, `/app/data/themes`), and the bundled ones are updated with the image. With `deploy/`, run `./deploy.sh pull && ./deploy.sh up`.

#### Pinning a version (Docker)

`latest` always points to the newest release, so `docker pull` can move you across a breaking change. For a production site, name the version you want:

| Tag                                 | Follows                                       |
| ----------------------------------- | --------------------------------------------- |
| `ghcr.io/takumi-mr/aegiscms:0.9.0`  | Nothing. This exact release only              |
| `ghcr.io/takumi-mr/aegiscms:0.9`    | Fixes (`0.9.1`, `0.9.2`, ...), but not `0.10` |
| `ghcr.io/takumi-mr/aegiscms:latest` | Every new release                             |

Before 1.0, a new minor version (`0.9` to `0.10`) can contain breaking changes, so `0.9` is a good choice: you get fixes by running `docker pull` again, and you move to the next minor version when you decide to, after reading its release notes. Version tags exist from `0.9.0` on.

### Binary

1. Stop the server.
2. Download the new archive and extract it into a **new folder**.
3. Copy your data and settings from the old folder: `aegis.db*`, `data/`, and your edited `config/` and `schemas/`. Compare the new `config/default.toml` and `schemas/` with yours, since new settings may have been added.
4. Use the bundled themes (`themes/`) from the new folder (they are updated with the release). `plugins/` is empty; copy over any plugins you placed there yourself. Plugins and themes installed from Admin Studio or the store are under `data/` with the shipped configuration (`[paths].plugins_dir = "data/plugins"`, `themes_dir = "data/themes"`), so they move with step 3. If you still have the old setting (`plugins_dir = "plugins"`), copy what you installed into the new `plugins/` and `themes/` ([configuration 2.5](configuration.md#25-paths--directories)).
5. Start the new binary, and keep the old folder until you are sure everything works.

If you run it as a service, point `WorkingDirectory` and `ExecStart` at the new folder.

## Check It Worked

- The log shows no errors, and `/` and `/admin/` open.
- Log in to Admin Studio, and open a few pages.

## Going Back

There is no downgrade step. A database that a newer version has updated is refused by an older version with a message like `The database has migration N applied, but this version of AegisCMS does not know it`. To go back, install the old version and [restore the backup](backup-restore.md) you took before updating. This is why the backup comes first.
