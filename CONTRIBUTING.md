# Contributing to AegisCMS

Bug reports, ideas and pull requests are welcome. Issues and pull requests may be written in English or Japanese.

Do not report security problems in public: see [SECURITY.md](SECURITY.md).

## Before you start

- For a large change (a new feature, a new dependency, a change to the API or the database), please open an issue first so we can agree on the direction.
- The official plugins are developed in [AegisCMS-Plugin](https://github.com/takumi-mr/AegisCMS-Plugin).

## Setting up

You need a stable Rust toolchain, Node.js 22 and [go-task](https://taskfile.dev/).

```bash
npm ci                                          # the three frontends are npm workspaces (one lock file at the root)
npx playwright install chromium                 # for the browser tests
task dev        # the server on port 8080
task dev:admin  # Admin Studio's dev server
```

The [development guide](docs/development.md) describes the tasks, CI, plugin builds and database tests.

## Checking your change

Run `task check` (versions, formatting, linting, Rust and frontend tests, and builds). Depending on what you changed, also run:

| Changed                                 | Also run                                                                               |
| --------------------------------------- | -------------------------------------------------------------------------------------- |
| A screen in `admin/`                    | `task test:e2e`                                                                        |
| `plugin-builder/` or `theme-builder/`   | `task test:e2e:plugin-builder` or `task test:e2e:theme-builder`                        |
| Database code, migrations or Redis code | `task docker:dbs:up`, then `task test:dbs` (a test that prints `Skipping` did not run) |

## Conventions

- Commit messages and pull request titles follow [Conventional Commits](https://www.conventionalcommits.org/), for example `fix(server): reject an empty slug`. Pull requests are squash-merged, and [releases are generated from these messages](docs/versioning.md#3-commit-messages-and-how-versions-go-up).
- Do not write raw HTML (such as a script or style element, or an HTML comment) in commit messages or pull request text. It breaks the release process, so describe it in words.
- Keep a pull request to one purpose.
- Documentation is written in English only. [README.ja.md](README.ja.md) is a short introduction, not a translation.
- Error messages returned by the API are in English. Text that visitors see is translated.

The full working rules, including those for AI agents, are in [AGENTS.md](AGENTS.md).

## License

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in AegisCMS by you, as defined in the Apache-2.0 license, shall be dual licensed under [MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE), without any additional terms or conditions.
