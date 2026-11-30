# Sample Landing Page "Hiyori Booking" (ひより予約)

**English** | [日本語](README.ja.md)

A one-page landing page (LP) for "Hiyori Booking", a fictional booking service. The service, the company, the figures and the testimonials are all fictional. The sample content is in Japanese.

![First view of the sample landing page "Hiyori Booking"](../../docs/images/landing-page-hero.png)

It follows a common landing page layout: header, first view, key figures, problems, features, three steps to get started, testimonials, pricing plans, FAQ, a sign-up form and a footer. It needs no theme of its own; it is built only with features built into AegisCMS.

| What                                             | Feature used                                                                                                                                                                                                                             |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Make the top page (`/`) the landing page         | `[theme].front_page = "page:home"` ([Theme Authoring Guide 3.1.1](../../docs/theme_authoring_guide.md))                                                                                                                                  |
| Drop the theme's header, footer and width limits | The static page layout "Blank LP" (`layout = "blank"`, the built-in `blank.html`)                                                                                                                                                        |
| The page body (HTML)                             | "Custom HTML" blocks (`core/html`, [Body Blocks](../../docs/blocks.md)). Dangerous elements and attributes (scripts, `on*`, and so on) are removed                                                                                       |
| The look (CSS)                                   | `[theme].custom_css` in `aegis.toml`. The public pages' CSP blocks style elements and style attributes written in the body ([docs/csp.md 6.1](../../docs/csp.md)). It goes into every page of the site, so it only targets `lp-` classes |
| Sign-up form                                     | The contact form (`[contact]` and the `core/contact-form` block in the body, [docs/contact.md](../../docs/contact.md)). Submissions are read in the admin screen's Inbox                                                                 |
| Opening and closing FAQ answers                  | The HTML details element (no JavaScript)                                                                                                                                                                                                 |
| Company and privacy policy pages                 | Ordinary static pages (shown with the bundled `default` theme)                                                                                                                                                                           |

| Content                                                                | Location                                          |
| ---------------------------------------------------------------------- | ------------------------------------------------- |
| Settings (top page, landing page CSS, sign-up form, notifications)     | [`aegis.toml`](aegis.toml)                        |
| The landing page body (comments mark the blocks and the form position) | [`home.html`](home.html)                          |
| The loading script (the landing page and 2 static pages)               | [`seed.mjs`](seed.mjs)                            |
| Database and uploaded files (not tracked by Git)                       | `site.db`, `uploads/` (created when you start it) |

## Starting It

Run these at the repository root. Rust, Node.js 18 or later, and [go-task](https://taskfile.dev) are required.

```bash
# Build Admin Studio (first time only)
task build:admin

# Create the administrator owner (password sample-password) and start the server
task demo:lp

# In another terminal, load the landing page and the static pages
task demo:lp:seed
```

<http://127.0.0.1:8080/> is the landing page, and <http://127.0.0.1:8080/admin/> is the admin screen (`owner` / `sample-password`). Nothing needs to be installed from the store.

Without go-task:

```bash
AEGIS_USER_PASSWORD=sample-password cargo run -p aegis-server -- -c examples/landing-page/aegis.toml user add owner --role admin
cargo run -p aegis-server -- -c examples/landing-page/aegis.toml run
node examples/landing-page/seed.mjs      # in another terminal
```

`seed.mjs` skips slugs that already exist, so you can run it as many times as you like. After editing `home.html`, `task demo:lp:seed -- --force` (or `node examples/landing-page/seed.mjs --force`) replaces the top page with the file's contents and publishes it again. To load into a different server or user, specify `--url` / `--user` / `--password` (or the environment variable `AEGIS_SEED_PASSWORD`).

After changing `custom_css`, restart the server (the config file is read at startup).

To start over, stop the server and delete `site.db*`, `uploads/`, `plugins/` and `themes/` in `examples/landing-page/`.

## What You Can Try

| Feature          | How to try it                                                                                                                                                                                                                   |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The landing page | `/`. The header links (features, pricing, FAQ) jump within the page. Narrow the window to about 390px and the sections stack in one column                                                                                      |
| Signing up       | Send the form at the bottom of the page. Input errors are shown on the form's page (`/contact`), and a successful send shows the completion message (`success_message`). The server log shows a `contact.received` notification |
| Reading sign-ups | Read the submissions in the admin screen's **Inbox** and mark them as read or done                                                                                                                                              |
| Editing the page | Open the static page `ひより予約` in the admin screen's **Editor**. The layout is "Blank LP" and the body is one Custom HTML block per section. Save and publish to update `/`                                                  |
| Other pages      | The footer's company and privacy policy links (`/company`, `/privacy`) are shown as the theme's static pages                                                                                                                    |
| CSP              | In the browser's developer tools, check that `style-src` in `Content-Security-Policy` has the hash of `custom_css` and no `'unsafe-inline'`                                                                                     |

## Making It Your Own

- Rewrite `home.html` and load it with `--force`, or edit the page directly in the admin screen. Separating a new section with `<!-- block -->` makes it one Custom HTML block.
- Change the colors with the variables at the top of `custom_css` (such as `--lp-accent`).
- For images, upload them in the admin screen and put the URL in the `src` of an `img` element (the illustrations in this sample are inline SVG, so it uses no external files).
- Change the sign-up fields with `[[contact.forms.fields]]`. To notify staff by email, set `channels = ["email"]` in `[notifications]` and configure an SMTP server ([docs/notifications.md](../../docs/notifications.md)).
