# AegisCMS Agent Operating Conventions (AGENTS.md)

The working rules of this project for AI agents and collaborators. The guide for external contributors is [CONTRIBUTING.md](CONTRIBUTING.md); when you change a rule such as the verification commands, update both.

---

## 1. Task and Progress Management (TODO List)

- **One place for status**: The project's progress, current status and open tasks are all managed in [TODO.md](TODO.md) at the root.
- **Resuming work**: When you start or resume work, read [TODO.md](TODO.md) first. Keep it in a state where reading it is enough to know the latest context and what to do next.
- **Updating is required**: **Whenever a fix or a feature is complete, update [TODO.md](TODO.md)** (check off the item, add next steps, update the status).
- **What the notes are for (not a changelog)**: **The notes section (「技術メモ・申し送り事項」) is not a place for a changelog**. Do not record implementation logs or change history. Record briefly only what someone resuming work needs: unresolved design decisions, known caveats and constraints, and environment-specific handover notes. Write feature specifications and design decisions in `docs/*.md`, and follow the history of the work in Git commit logs and pull requests. Remove the notes of finished tasks to keep TODO.md clean.

---

## 1a. Implementation Rules

- **Documentation is English only**: Write Markdown such as `README.md` and `docs/` in English, and do not create Japanese versions (`*.ja.md`). The exceptions are [README.ja.md](README.ja.md) at the root (a short entry page for Japanese readers) and `TODO.md` (development notes, written in Japanese). `README.ja.md` is not a translation, so do not add to it when you change `README.md`. Do not write anything in it that goes out of date, such as feature lists, configuration keys, version numbers or figures.
- **API error messages are English only**: Error messages returned by the REST API (such as `error` in JSON) are in English and are not localized (the locale setting does not switch them). A client that wants to show text per language translates it on its side from machine-readable values such as `code`. Text shown on visitors' screens (such as the built-in templates) is localized with `[theme].locale`. See [docs/architecture.md, section 19](docs/architecture.md#19-internationalization-policy).

---

## 2. Development Environment and Basic Commands (go-task)

Run the main build, test and verification steps with the `task` command at the project root.

```bash
# List all tasks
task

# Run all checks before a PR or commit (fmt, prettier, clippy, oxlint, test, admin:build)
task check

# Start the core server (port 8080)
task dev

# Run the automatic SQLite migration of the declarative schemas
task migrate

# Back up / restore the database and the upload storage together
task dump
task restore

# Run the tests of the whole workspace
task test

# Run the Admin Studio unit tests (Vitest)
task test:admin

# Run the Admin Studio Storybook interaction tests (Vitest Browser Mode)
task test:storybook

# Static analysis and lint (zero warnings: Clippy for Rust, oxlint for Admin Studio)
task lint
task lint:admin

# Apply / check code formatting (Rust: rustfmt)
task fmt
task fmt:check

# Apply / check code formatting (Admin Studio: Prettier)
task fmt:admin
task fmt:admin:check

# Apply / check formatting (all Markdown in the repository: Prettier)
task fmt:md
task fmt:md:check

# Production build / development server of the Admin Studio frontend
task build:admin
task dev:admin

# Build / run the Docker image
task docker:build
task docker:run
```

### 2a. Verifying Against Real PostgreSQL / MySQL / Redis

The Rust tests in CI also run with PostgreSQL, MySQL and Redis started (when a test cannot connect, it prints `Skipping ...` and counts as passed, so CI fails if that appears). A local `task test` skips them when there are no containers, so **for the following changes, also run the tests locally against real containers before opening a PR**.

- Applies to: `crates/aegis-db` (`postgres.rs`, `mysql.rs`, `migrations/`), SQL in crates that use the database directly (`aegis-backup`, `aegis-comments` and so on), and the cache and event bus (Redis in `aegis-cache`)
- An example of why: with the default character set of MySQL 8.0 (utf8mb4), `init` stops when an index exceeds 3072 bytes (the index of `_aegis_purchases`, present since v0.6.0, did). SQLite does not show this

```bash
# Start the containers (PostgreSQL 16 :5432 / MySQL 8.0 :3306 / Redis 7 :6379)
task docker:dbs:up

# Run the integration tests against the real databases
task test:dbs

# To run every test that uses a real database, crate by crate
cargo test -p aegis-db --tests
cargo test -p aegis-backup --test cross_db_roundtrip

# Stop and remove them when done (the database data is deleted too)
task docker:dbs:down
```

- **A test that printed `Skipping` has not verified anything**. Check that the containers are running (that the ports accept connections).
- When you add or change a migration (`crates/aegis-db/migrations/{sqlite,postgres,mysql}/`), run it on the real database for all three dialects. As a rule, do not edit a released step (its checksum changes) ([docs/versioning.md, section 6](docs/versioning.md#6-policy-for-updating-table-definitions)).
- The length of MySQL indexes is also checked without a real database by `crates/aegis-db/tests/mysql_index_size.rs` (for an index over four `VARCHAR(255)` columns, limit the prefix length, as in `col(64)`).
- To measure coverage including the real databases, start the containers and run `task coverage`.

### 2b. Updating `admin/package-lock.json` on Windows

Regenerating the lock file on Windows moves the top-level `@emnapi/core` and `@emnapi/runtime` that `npm ci` on Linux needs (`npm ci` on Windows passes, so you do not notice it locally). Check the diff before committing, restore every entry other than the dependencies you meant to change, and confirm that `npm --prefix admin ci` passes.

---

## 3. Branch Strategy

- **Main branch (`main`)**:
    - A stable code base that always builds and passes the tests.
    - Direct pushes are not allowed as a rule, except in the early prototype phase. Develop features on a working branch.
- **Working branch names**:
    - `feat/<feature-name>`: a new feature (e.g. `feat/streaming-rewriter`, `feat/schema-relations`)
    - `fix/<bug-name>`: a bug fix (e.g. `fix/wasm-timeout-trap`, `fix/cors-preflight`)
    - `refactor/<scope>`: refactoring (e.g. `refactor/ast-visitor`)
    - `docs/<topic>`: adding or revising documentation (e.g. `docs/plugin-sdk-guide`)
    - `chore/<task>`: build setup, CI/CD, dependency updates (e.g. `chore/ci-setup`)

---

## 4. Commit Message Convention

Follow the Conventional Commits format.

```text
<type>(<scope>): <subject>

[optional body]
```

- **Type**:
    - `feat`: a new feature
    - `fix`: a bug fix
    - `docs`: changes to documentation or TODO.md only
    - `style`: formatting, whitespace and other changes that do not affect the meaning of the code
    - `refactor`: refactoring that neither fixes a bug nor adds a feature
    - `perf`: a code change that improves performance
    - `test`: adding tests or fixing existing ones
    - `chore`: changes to the build process or supporting tools
- **Scope (main modules)**:
    - `core`: `crates/aegis-core`
    - `ast`: `crates/aegis-ast`
    - `schema`: `crates/aegis-schema`
    - `runtime`: `crates/aegis-runtime`
    - `server`: `crates/aegis-server`
    - `admin`: `admin/` (the Admin Studio frontend)
    - `plugin-builder`: `plugin-builder/` (Plugin Builder: an editor and execution sandbox for developing plugins)
    - `theme-builder`: `theme-builder/` (Theme Builder: an editor with live preview for developing themes), `crates/aegis-server/src/theme_dev.rs` (the development server `aegis-server theme dev`)
    - `plugin`: `sdk/` (Wasm plugin templates and samples), `crates/aegis-plugin-sdk`
- **Do not write raw HTML (`<script>` / `<style>` and so on) in commit messages or PR bodies**: release-please reads the body of the release PR as HTML, so the tag and the GitHub Release are not created. Backticks do not prevent it, so write it in words, as in "script element" (checked by `commit-lint.yml`; [docs/versioning.md, section 3](docs/versioning.md#3-commit-messages-and-how-versions-go-up)).
- **Breaking changes** take a `!`, as in `feat(scope)!:`, or `BREAKING CHANGE:` in the body. release-please decides the version, tag and CHANGELOG automatically from this convention ([docs/versioning.md](docs/versioning.md)).
- **Examples**:
    - `feat(ast): integrate lol-html streaming rewriter for security attributes`
    - `fix(runtime): resolve msvc trap handling in wasm engine`
    - `feat(admin): add category selection dropdown to content editor`
    - `feat(theme-builder): add a theme dev server and a live-preview editor`
    - `docs: update TODO.md with Phase 2 progress`

---

## 5. Pull Request Workflow

1. **Single responsibility**:
    - Each PR concentrates on one purpose or task, at a size that is easy to review.
2. **Local verification checklist before opening a PR (all required)**:
    - [ ] `node scripts/check-versions.mjs` (`task version:check`) reports no mismatched version strings
    - [ ] `cargo test --workspace` passes 100%
    - [ ] `cargo fmt --check` reports no violations
    - [ ] `cargo clippy --workspace -- -D warnings` reports no warnings
    - [ ] (Frontend changes) `npm --prefix admin run test:unit` passes 100%
    - [ ] (Frontend changes) `npm --prefix admin run test:storybook` passes 100%
    - [ ] (Frontend changes) `npm --prefix admin run build` succeeds
    - [ ] (Frontend changes) `npm --prefix admin run format:check` reports no violations (VS Code formats on save)
    - [ ] (Frontend changes) `npm --prefix admin run lint` (oxlint `--deny-warnings`) reports no warnings
    - [ ] (Markdown changes) `task fmt:md:check` (`npx prettier@3.9.10 --check "**/*.md"`) reports no violations (VS Code formats on save; exclusions are in `.prettierignore`)
    - [ ] (Plugin Builder changes) `npm --prefix plugin-builder run test`, `run test:e2e`, `run build`, `run format:check` and `run lint` all pass
    - [ ] (Theme Builder changes) `npm --prefix theme-builder run test`, `run test:e2e`, `run build`, `run format:check` and `run lint` all pass
    - [ ] (Database, migration or Redis changes) run `task test:dbs` against real containers as in 2a of this file, and write the result in the PR's verification section
3. **PR template structure** ([.github/pull_request_template.md](.github/pull_request_template.md). The body may be written in Japanese or English. Do not add HTML comments to the template: `commit-lint.yml` rejects them):
    - **Summary**: the background and purpose of the change, briefly.
    - **Changes**: a list of what was added and fixed.
    - **Verification**: the tests run, end-to-end checks, screenshots or logs.
    - **Related**: links to the matching items in [TODO.md](TODO.md).
4. **Merge policy**:
    - **Squash and Merge** is recommended as a rule, to keep the history of `main` clean and traceable.
