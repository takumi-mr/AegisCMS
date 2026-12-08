# AegisCMS TODO

> [!NOTE]
> Read this when resuming work. Update it when each piece of work is done.
> Do not keep finished tasks. Before removing one, write specifications in `docs/*.md` or `admin/README.md`, design decisions and caveats in [docs/architecture.md](docs/architecture.md), and development procedures in [docs/development.md](docs/development.md).
> **Technical notes are not a changelog**. Do not record implementation logs or change history; record only unresolved design issues and known caveats. Follow the history in Git commit logs and pull requests.

---

## Next Tasks

(None)

---

## Technical Notes and Handover

- The official translation plugin (`official-translate` in AegisCMS-Plugin) has not been measured for whether translating a long article with Claude finishes within the 10 seconds of one HTTP request. If it does not, decide whether to raise the HTTP limit for the `translate` hook only ([docs/i18n.md, section 6.3](docs/i18n.md#63-jobs)).

---

## Backlog

- (Postponed) Let the titles and field labels written in the configuration file for a contact form be given per language. Today only the built-in defaults follow the page's language. Leave it as it is for now (the policy is not to over-build; a site that needs more can use an external form service. [docs/i18n.md, section 8](docs/i18n.md#8-apis-and-related-features)).
- When a stable TypeScript 7.1 is released, replace the side-by-side setup in `admin/package.json` (`typescript` is the TypeScript 6 compatibility package, `@typescript/native` is the 7 used for `tsc`) with a single `typescript`. The two are installed because Storybook's docgen cannot use the TypeScript 7.0 API. When switching back, check that `build-storybook` shows no TypeScript warnings and that Controls lists the props, and regenerate the license list (`task licenses:generate`).
