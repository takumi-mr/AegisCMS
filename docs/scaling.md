[← Back to the documentation index](README.md)

**English** | [日本語](scaling.ja.md)

# Running several instances

The requirements and procedures for serving one site from several AegisCMS instances behind a load balancer. They are the same on Kubernetes (k3s and others), Docker Compose, or VMs.

If you only want to publish several **sites** from one server, you do not need this document. Use the setup in [`deploy/`](../deploy/README.md).

> [!IMPORTANT]
> Some changes made in Admin Studio do not reach every instance until it restarts. Read [4. How changes propagate](#4-how-changes-propagate) before you decide how to operate the site.

## 1. Required setup

```text
                    ┌─ AegisCMS 1 ─┐     ┌─ PostgreSQL / MySQL
 Load balancer ─────┼─ AegisCMS 2 ─┼─────┼─ Redis
 (terminates HTTPS) └─ AegisCMS 3 ─┘     └─ S3-compatible storage
```

| Item     | Setting                            | Why                                                                                    |
| -------- | ---------------------------------- | -------------------------------------------------------------------------------------- |
| Database | PostgreSQL / MySQL in `[database]` | SQLite is for a single instance. The same applies to a separate `[forum].database_url` |
| Cache    | `[cache].backend = "redis"`        | Shares sessions, rate limits, and change notifications between instances               |
| Storage  | `[storage].backend = "s3"`         | With `local`, a file exists only on the instance that received the upload              |

```toml
[database]
url = "postgres://aegis:PASSWORD@db:5432/aegis"

[cache]
backend = "redis"

[cache.redis]
url = "redis://redis:6379"

[storage]
backend = "s3"
# For [storage.s3], see section 2.3 of the configuration reference

[search]
index_dir = "data/search" # a separate directory on each instance
```

If you connect a second instance to the same database with `backend = "memory"`, the second instance does not start. See the [configuration reference](configuration.md) for each item.

- **Keep the data in Redis.** It holds more than a cache: plugin settings, plugin key-value data, and coupon usage counts are there too. Enable persistence, and do not let Redis evict keys when memory runs short (`maxmemory-policy noeviction`).
- **Do not make the whole S3 bucket public.** Contact form attachments (`contact/`) are in the same bucket ([Contact forms](contact.md)).
- Synchronize the clocks of the instances (NTP or similar). The lock for sending notifications uses the time.

## 2. What must match, and what each instance keeps

**Keep these identical on every instance:**

- The AegisCMS version
- Configuration files (`aegis.toml` and others) and environment variables, including secrets
- `schemas/` and `queries/`
- Whatever you put into `themes_dir` and `plugins_dir` by hand

Build themes and plugins that you place by hand into the container image, or have your deployment process put the same files on every instance. Those installed from Admin Studio or the store are distributed automatically ([4](#installing-themes-and-plugins)). Give each instance its own `themes_dir` and `plugins_dir`.

**Each instance keeps its own (do not share):**

- The search index (`[search].index_dir`). It is rebuilt in the background at every start, and changes reach each instance through Redis. Do not point several instances at one directory.
- In-process caches such as render results. Nothing to configure.

## 3. Load balancer

- **Sticky sessions are not needed.** Login state is in Redis. The one exception: only the instance that started a broken link check knows that it is still running.
- **Client IP**: set `[audit].trust_forwarded_for = true`, and if there are two or more proxies, set `forwarded_for_hops` to match. Make sure AegisCMS cannot be reached without going through the proxy ([configuration reference, section 4](configuration.md#4-operating-behind-a-reverse-proxy)).
- **Health check**: `GET /health`. It only shows that the process answers; it says nothing about the database or Redis, so monitor those separately. Do not expose it to the internet.
- **Metrics**: `/metrics` reports one instance. Scrape every instance and aggregate ([Audit log](audit.md)).
- **Shutdown**: on `SIGTERM`, the server finishes the requests in progress and then stops.

## 4. How changes propagate

### Applied to every instance at once

- Creating, updating, and publishing content (including search and declarative query results)
- Installing themes and plugins ([below](#installing-themes-and-plugins))
- Switching themes (**when the theme is installed on every instance**). The choice is saved in the database and takes precedence over `[theme].active`
- Enabling, disabling, ordering, and configuring plugins (**when they are installed on every instance**)
- The system operation settings, such as maintenance mode
- Redirects, notice banners, and notification templates
- Logins, logouts, permission changes, and rate limits

Every instance runs scheduled publishing and notification delivery, but a lock in the database keeps them from happening twice. A notification can, rarely, arrive twice if the instance sending it stops midway.

### Applied after restarting every instance

These are saved in the database, but instances other than the one that received the change keep the old value until they restart. After saving, restart the instances one at a time.

- Site name, favicon, and the previous/next article settings
- SEO & Bot
- Common HTTP headers (CSP and others)

"Public URLs" takes effect on restart, as on a single instance. Restart all instances together so that old and new URLs are not mixed.

### Installing themes and plugins

A ZIP installed from Admin Studio or the store is saved in the database, and each instance unpacks it into its own `plugins_dir` / `themes_dir`. Instances added later do so when they start. One ZIP can be up to 16 MiB.

- After updating a plugin that is already loaded, the new version is used once you restart, or disable and re-enable it, as on a single instance.
- Only packages installed on a version with this feature, while running several instances, are distributed. Install anything older again.
- To remove a package, stop distributing it with `aegis-server package forget plugin <name>` (`theme` for a theme), then delete the directory on every instance and restart. Deleting the directory alone brings it back at the next start.
- [Backups](backup-restore.md) do not include themes and plugins. Install them again where you restore.

## 5. Upgrades and backups

**Stop every instance before you upgrade AegisCMS.**

1. Take a [backup](backup-restore.md).
2. Stop all instances. On Kubernetes, set the Deployment's `strategy.type` to `Recreate`.
3. Bring the version, configuration, themes, and plugins of every instance up to date.
4. Start all instances. Database migrations, and the preparation of tables for your schemas and queries, run automatically at startup. On PostgreSQL and MySQL, instances that start together do this one at a time.

Check [Updating](upgrade.md) for version-specific steps.

An update that changes declarative query definitions also requires stopping every instance ([queries.md 4.2](queries.md#42-updates-that-change-the-definition-multiple-servers)).

Running the backup on one instance is enough. Stop every instance before you restore.
