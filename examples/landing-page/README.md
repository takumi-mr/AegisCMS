# Sample Landing Page "Hiyori Booking" (ひより予約)

**English** | [日本語](README.ja.md)

A landing page (LP) for "Hiyori Booking", a fictional booking service. A theme made for it (`hiyori`), the landing page body, and news, company and other pages make one site. The service, the company, the figures and the testimonials are all fictional. The sample content is in Japanese.

![First view of the sample landing page "Hiyori Booking"](../../docs/images/landing-page-hero.png)

![Pricing plans (switching between monthly and yearly billing)](../../docs/images/landing-page-pricing.png)

The page follows a common landing page layout:

1. First view
2. Customers (scrolling logos)
3. Key figures
4. Problems and the solution
5. Features
6. Before and after comparison
7. Three steps to start
8. Testimonials
9. Pricing plans
10. FAQ
11. Sign-up form
12. News

## How It Works

| What                               | How                                                                                                                                                                                                                                                                                       |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Make the top page (`/`) the LP     | `[theme].front_page = "page:home"` ([Theme Authoring Guide 3.1.1](../../docs/theme_authoring_guide.md))                                                                                                                                                                                   |
| A layout only for the landing page | A static page whose `layout` is `"landing"` is shown with the theme's `templates/landing.html`. The theme draws the header and footer; the full-width sections come from the body                                                                                                         |
| The landing page body              | One "Custom HTML" block (`core/html`, [Body Blocks](../../docs/blocks.md)) per section. Dangerous elements and attributes (scripts, `on*`, and so on) are removed. The source is [`home.html`](home.html)                                                                                 |
| The look                           | The theme's [`assets/style.css`](themes/hiyori/assets/style.css). The public pages' CSP blocks style elements and style attributes written in the body, so everything is done with classes ([docs/csp.md 6.1](../../docs/csp.md))                                                         |
| Motion                             | The theme's [`assets/site.js`](themes/hiyori/assets/site.js) (table below). It is loaded as a theme file, so it runs under the CSP's `script-src 'self'`. It finds its targets by `data-*` attributes in the body                                                                         |
| Sign-up form                       | The contact form (`[contact]` and the `core/contact-form` block in the body, [docs/contact.md](../../docs/contact.md)), styled by the theme's CSS. Submissions are read in the admin screen's Inbox                                                                                       |
| News                               | The latest 3 articles below the landing page. The template reads the result of the declarative query [`queries/latest_news.yaml`](queries/latest_news.yaml) as `queries.latest_news` ([docs/queries.md](../../docs/queries.md)). The theme also draws the news list and the article pages |
| Other pages                        | The company, privacy policy, contact and 404 pages use the theme's templates and share the landing page's design                                                                                                                                                                          |
| Theme text                         | [`locales/ja.json` and `en.json`](themes/hiyori/locales) (`{{ t("theme.hiyori.…") }}`). With `[theme].locale = "en"`, the theme's own text is in English                                                                                                                                  |

What `site.js` adds is listed below. Without JavaScript, all of the content can still be read (the figures show their final values, the prices are monthly, and every element is visible from the start).

| Motion                                                                        | Hook in the body or the theme                              |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------- |
| The header is transparent over the first view and turns white when you scroll | `[data-site-header]`                                       |
| Mobile menu (opened and closed by CSS alone; closes when a link is tapped)    | The checkbox `#site-nav-toggle`                            |
| Marks the menu item of the section in view                                    | Header links such as `/#features` and the sections' `id`   |
| Elements fade in as you scroll                                                | `data-reveal`                                              |
| Figures count up                                                              | `data-count-to="68"`                                       |
| Monthly and yearly pricing toggle                                             | `data-billing`, `data-price-monthly` / `data-price-yearly` |
| A sign-up button fixed to the bottom on phones (hidden at the form)           | `[data-sticky-cta]` (`landing.html`)                       |
| Back to top button                                                            | `[data-to-top]`                                            |

Browsers set to reduce motion (`prefers-reduced-motion`) get no animation.

| Content                                                                     | Location                                                   |
| --------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Settings (theme, top page, sign-up form, notifications)                     | [`aegis.toml`](aegis.toml)                                 |
| The `hiyori` theme (templates, CSS, script, text, preview image)            | [`themes/hiyori/`](themes/hiyori)                          |
| The landing page body (comments mark the blocks and the form position)      | [`home.html`](home.html)                                   |
| The news query                                                              | [`queries/latest_news.yaml`](queries/latest_news.yaml)     |
| The loading script (the landing page, 2 static pages and 3 news articles)   | [`seed.mjs`](seed.mjs)                                     |
| Database, uploaded files and packages installed from the store (not in Git) | `site.db`, `uploads/`, `data/` (created when you start it) |

The theme is read through `[paths].bundled_themes_dir` (read-only bundled themes). Themes installed from the store or uploaded in the admin screen go to `data/themes/`, so this theme's files are never overwritten.

## Starting It

Run these at the repository root. Rust, Node.js 18 or later, and [go-task](https://taskfile.dev) are required.

```bash
# Build Admin Studio (first time only)
task build:admin

# Create the administrator owner (password sample-password) and start the server
task demo:lp

# In another terminal, load the landing page, the static pages and the news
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

To start over, stop the server and delete `site.db*`, `uploads/` and `data/` in `examples/landing-page/`.

## Editing the Theme with a Live Preview

The theme dev server shows the templates and CSS without a database while you edit ([Theme Authoring Guide 7](../../docs/theme_authoring_guide.md)). Saving reloads the browser, and anything the CSP blocks is shown on the page.

```bash
cargo run -p aegis-server -- theme dev examples/landing-page/themes/hiyori -l ja
```

To check against the real content on the sample server (`task demo:lp`), add `reload_templates = true` to `[theme]` in `aegis.toml` so that template changes need no restart (CSS and script changes only need a browser reload).

## What You Can Try

| Feature          | How to try it                                                                                                                                                                                                               |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The landing page | `/`. Scroll to see the header, the figures and the cards move. Press "年払い" (yearly) in the pricing section to change the prices. At about 390px wide, the menu becomes a drawer and a sign-up button stays at the bottom |
| Signing up       | Send the form at the bottom of the page. A successful send shows the theme's `contact.html` completion screen, and the server log shows a `contact.received` notification                                                   |
| Reading sign-ups | Read the submissions in the admin screen's **Inbox** and mark them as read or done                                                                                                                                          |
| Editing the page | Open the static page `ひより予約` in the admin screen's **Editor**. The body is one Custom HTML block per section. Save and publish to update `/`                                                                           |
| News             | Publish an article in the admin screen and it appears in the landing page's news and at `/articles`                                                                                                                         |
| Other pages      | `/company`, `/privacy`, `/contact` and a URL that does not exist (404), all with the landing page's header and footer                                                                                                       |
| CSP              | In the browser's developer tools, check that `Content-Security-Policy` has no `'unsafe-inline'` and that the console shows no violations                                                                                    |

## Making It Your Own

- Rewrite `home.html` and load it with `--force`, or edit the page directly in the admin screen. Separating a new section with `<!-- block -->` makes it one Custom HTML block.
- Change the colors with the variables at the top of the theme's `style.css` (such as `--accent`).
- The header menu (links such as `#features`) is in the theme's `templates/header.html`. Keep it in step with the `id` of the sections in the body.
- For images, upload them in the admin screen and put the URL in the `src` of an `img` element (the illustrations in this sample are inline SVG, so it uses no external files).
- Change the sign-up fields with `[[contact.forms.fields]]`. To notify staff by email, set `channels = ["email"]` in `[notifications]` and configure an SMTP server ([docs/notifications.md](../../docs/notifications.md)).
- To use the theme on another site, copy `themes/hiyori/` to that site's theme directory, or zip it and upload it in the admin screen.
