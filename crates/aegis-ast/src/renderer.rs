use crate::inline::{plain_text, render_inline};
use crate::node::BlockNode;
use lol_html::{element, HtmlRewriter, Settings};

pub fn escape_html(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#x27;"),
            _ => output.push(c),
        }
    }
    output
}

/// SVG・MathML の要素名と重なるため、カスタム要素名に使えない名前（HTML Living Standard）
const RESERVED_CUSTOM_ELEMENT_NAMES: &[&str] = &[
    "annotation-xml",
    "color-profile",
    "font-face",
    "font-face-src",
    "font-face-uri",
    "font-face-format",
    "font-face-name",
    "missing-glyph",
];

/// ブロック名（`acme/widget`）から、カスタム要素のタグ名（`acme-widget`）を作る。
/// 妥当なカスタム要素名（ASCII 小文字で始まり、ハイフンを含み、使える文字は小文字・数字・`-`・`.`・`_`）に
/// ならない名前は `None`。`script` のような通常の要素名や、空白・`>`・`=` を含む名前を弾く
fn custom_element_tag(name: &str) -> Option<String> {
    let tag = name.replace('/', "-").to_ascii_lowercase();
    let valid = tag.starts_with(|c: char| c.is_ascii_lowercase())
        && tag.contains('-')
        && tag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_'))
        && !RESERVED_CUSTOM_ELEMENT_NAMES.contains(&tag.as_str());
    valid.then_some(tag)
}

/// 属性の値の文字参照を、URL のスキームを確かめるのに要る分だけ解釈する。lol_html が渡す属性の値は
/// 文字参照を解釈する前のものだが、ブラウザは解釈してから URL として扱う（`&#106;avascript:` は
/// `javascript:` として動く）ので、解釈してから確かめないとすり抜ける。数値の参照（10 進・16 進。`;` の
/// 省略・先頭の 0 も）と、スキームを隠すのに使える名前付きの参照を解釈する。それ以外はそのまま残す
fn decode_char_refs(val: &str) -> String {
    const NAMED: &[(&str, char)] = &[
        ("colon", ':'),
        ("tab", '\t'),
        ("newline", '\n'),
        ("nbsp", '\u{a0}'),
        ("amp", '&'),
        ("sol", '/'),
        ("lpar", '('),
        ("rpar", ')'),
        ("quot", '"'),
        ("apos", '\''),
        ("lt", '<'),
        ("gt", '>'),
    ];
    let mut out = String::with_capacity(val.len());
    let mut rest = val;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let mut consumed = None;
        if let Some(num) = after.strip_prefix('#') {
            let (hex, digits) = match num.strip_prefix(['x', 'X']) {
                Some(h) => (true, h),
                None => (false, num),
            };
            let len = digits
                .find(|c: char| {
                    !(if hex {
                        c.is_ascii_hexdigit()
                    } else {
                        c.is_ascii_digit()
                    })
                })
                .unwrap_or(digits.len());
            if len > 0 {
                let code = u32::from_str_radix(&digits[..len], if hex { 16 } else { 10 }).ok();
                let semi = usize::from(digits[len..].starts_with(';'));
                out.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
                consumed = Some(1 + usize::from(hex) + len + semi);
            }
        } else {
            let name_len = after
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(after.len());
            let name = after[..name_len].to_ascii_lowercase();
            if let Some((_, c)) = NAMED.iter().find(|(n, _)| *n == name) {
                out.push(*c);
                consumed = Some(name_len + usize::from(after[name_len..].starts_with(';')));
            }
        }
        match consumed {
            Some(n) => rest = &after[n..],
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Unsafe URI schemes blocked on URL-bearing attributes in sanitized HTML mode.
/// The value is checked after decoding character references, as browsers do
pub(crate) fn is_unsafe_uri(val: &str) -> bool {
    let decoded = decode_char_refs(val);
    let normalized: String = decoded
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    normalized.starts_with("javascript:")
        || normalized.starts_with("vbscript:")
        || normalized.starts_with("data:text/html")
        || normalized.starts_with("data:application/xhtml+xml")
}

/// Sanitizes a raw HTML fragment using `lol_html`, stripping executable scripts,
/// dangerous embedded frames/objects, inline event handlers (`on*`), and `javascript:` URLs.
pub fn sanitize_html_fragment(raw: &str) -> String {
    sanitize_html_fragment_with_frames(raw, &[])
}

/// Longest file name (in characters) of a code block that is written to `data-filename`
const MAX_FILENAME_CHARS: usize = 120;

/// Attributes kept on an allowed `<iframe>` (everything else, e.g. `srcdoc` or `name`, is removed)
const FRAME_ATTRIBUTES: &[&str] = &[
    "src",
    "title",
    "width",
    "height",
    "allow",
    "allowfullscreen",
    "loading",
    "referrerpolicy",
    "sandbox",
    "class",
    "style",
    "frameborder",
];

/// Whether `src` is an `https://` URL on one of `frame_domains` (exact host; no user info or port)
fn is_allowed_frame_src(src: &str, frame_domains: &[String]) -> bool {
    let src = src.trim();
    let Some(rest) = src
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .map(|_| &src[8..])
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.contains(['@', ':', '\\']) && frame_domains.iter().any(|d| d.eq_ignore_ascii_case(host))
}

/// [`sanitize_html_fragment`], but keeps an `<iframe>` whose `src` is `https://` on one of
/// `frame_domains` (a plugin's `embed.frame_domains`), with only the attributes in
/// `FRAME_ATTRIBUTES`. Other frames are removed as usual
pub fn sanitize_html_fragment_with_frames(raw: &str, frame_domains: &[String]) -> String {
    let mut output = Vec::with_capacity(raw.len());
    let settings = Settings::new()
        .append_element_content_handler(element!(
            "script, object, embed, applet, base, meta",
            |el| {
                el.remove();
                Ok(())
            }
        ))
        .append_element_content_handler(element!("iframe", |el| {
            let allowed = el
                .get_attribute("src")
                .is_some_and(|src| is_allowed_frame_src(&src, frame_domains));
            if !allowed {
                el.remove();
                return Ok(());
            }
            let extra: Vec<String> = el
                .attributes()
                .iter()
                .map(|attr| attr.name())
                .filter(|name| !FRAME_ATTRIBUTES.contains(&name.to_ascii_lowercase().as_str()))
                .collect();
            for name in extra {
                el.remove_attribute(&name);
            }
            Ok(())
        }))
        .append_element_content_handler(element!("*", |el| {
            let to_remove: Vec<String> = el
                .attributes()
                .iter()
                .filter_map(|attr| {
                    let name = attr.name().to_ascii_lowercase();
                    let val = attr.value();
                    if name.starts_with("on")
                        || name == "srcdoc"
                        || (matches!(
                            name.as_str(),
                            "href" | "src" | "action" | "formaction" | "xlink:href"
                        ) && is_unsafe_uri(&val))
                    {
                        Some(attr.name())
                    } else {
                        None
                    }
                })
                .collect();

            for attr_name in to_remove {
                el.remove_attribute(&attr_name);
            }
            Ok(())
        }));

    let mut rewriter = HtmlRewriter::new(settings, |c: &[u8]| output.extend_from_slice(c));
    if rewriter.write(raw.as_bytes()).is_ok() && rewriter.end().is_ok() {
        String::from_utf8(output).unwrap_or_else(|_| escape_html(raw))
    } else {
        escape_html(raw)
    }
}

/// Holds back the `<iframe>`s in already-sanitized HTML until the visitor consents to `category`
/// (`[consent]`): `src` becomes `data-src` and `data-aegis-consent="<category>"` is added, which the
/// consent script turns back into `src` once the category is granted. Frames on `exempt_hosts`
/// (exact host, case-insensitive) and frames without `src` are left as they are. Returns the HTML
/// and the number of frames held back
pub fn hold_frames_for_consent(
    html: &str,
    category: &str,
    exempt_hosts: &[String],
) -> (String, usize) {
    let held = std::cell::Cell::new(0usize);
    let mut output = Vec::with_capacity(html.len());
    let settings = Settings::new().append_element_content_handler(element!("iframe[src]", |el| {
        let src = el.get_attribute("src").unwrap_or_default();
        let host = src
            .trim()
            .split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))
            .unwrap_or("");
        if exempt_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            return Ok(());
        }
        el.remove_attribute("src");
        el.set_attribute("data-src", &src)?;
        el.set_attribute("data-aegis-consent", category)?;
        held.set(held.get() + 1);
        Ok(())
    }));
    let mut rewriter = HtmlRewriter::new(settings, |c: &[u8]| output.extend_from_slice(c));
    if rewriter.write(html.as_bytes()).is_ok() && rewriter.end().is_ok() {
        if let Ok(out) = String::from_utf8(output) {
            return (out, held.get());
        }
    }
    // 書き換えに失敗したら、同意の前に読み込まないよう iframe ごと取り除く
    (sanitize_html_fragment(html), 0)
}

/// Renders custom HTML/JS inside an opaque-origin `<iframe sandbox="allow-scripts ...">`
/// with automatic height synchronization via `postMessage`.
fn render_sandboxed_html(raw: &str) -> String {
    let srcdoc_document = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\">\
        <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
        <style>html,body{{margin:0;padding:0;font-family:system-ui,-apple-system,sans-serif;}}</style>\
        </head><body>{raw}<script>\
        (function(){{\
            function sync(){{\
                var h=Math.max(document.documentElement.scrollHeight,document.body?document.body.scrollHeight:0);\
                parent.postMessage({{type:'aegis-sandbox-resize',height:h}},'*');\
            }}\
            window.addEventListener('load',sync);\
            if(typeof ResizeObserver!=='undefined'){{\
                new ResizeObserver(sync).observe(document.documentElement);\
            }}\
            sync();\
        }})();\
        </script></body></html>"
    );

    // Strict CSP: `srcdoc` の文書は親の CSP を引き継ぐので、中のインラインの `<style>` と `<script>`
    // （この関数が足したものと、サンドボックスにするために管理者が書いたもの）のハッシュを CSP に足す。
    // ハッシュは親のページにも効くが、許すのは「まったく同じ中身の」スクリプトだけで、親のページに
    // その script 要素を置く経路はない（本文の HTML はサニタイズし、ブロック名からはタグを作らない
    // [`custom_element_tag`]）。この前提を崩す変更をするときは、ここも見直すこと
    aegis_core::csp::record_styles_in(&srcdoc_document);
    aegis_core::csp::record_inline_scripts_in(&srcdoc_document);
    let escaped_srcdoc = escape_html(&srcdoc_document);
    // Parent-side listener is idempotent (guarded by window.__aegisSandboxInit)
    let html = format!(
        "<iframe class=\"aegis-html-sandbox\" sandbox=\"allow-scripts allow-forms allow-popups\" referrerpolicy=\"no-referrer\" loading=\"lazy\" srcdoc=\"{escaped_srcdoc}\"></iframe>\
        <script>(function(){{\
            if(window.__aegisSandboxInit)return;\
            window.__aegisSandboxInit=true;\
            window.addEventListener('message',function(e){{\
                if(!e.data||e.data.type!=='aegis-sandbox-resize'||typeof e.data.height!=='number')return;\
                var frames=document.querySelectorAll('iframe.aegis-html-sandbox');\
                for(var i=0;i<frames.length;i++){{\
                    if(frames[i].contentWindow===e.source){{\
                        frames[i].style.height=Math.max(16,Math.min(e.data.height,20000))+'px';\
                        break;\
                    }};\
                }};\
            }});\
        }})();</script>\n"
    );
    aegis_core::csp::record_inline_scripts_in(&html);
    html
}

/// 注記（`core/callout`）の種類。GitHub のアラートと同じ
pub const CALLOUT_VARIANTS: [&str; 5] = ["note", "tip", "important", "warning", "caution"];

/// タスクリストの項目（`core/list-item` の `checked` 属性が真偽値）なら、チェック済みかどうか。
/// 属性が無ければ通常の項目で `None`
fn task_state(item: &BlockNode) -> Option<bool> {
    item.attributes.get("checked").and_then(|v| v.as_bool())
}

/// 空でない文字列の属性
fn attr_str<'a>(node: &'a BlockNode, key: &str) -> Option<&'a str> {
    node.attributes
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// 段落が URL だけ（`https://…` 1 つ）のときの、リンクカードの HTML。
/// サイトごとのコードは持たず、ホストから機械的に決めた値を属性に出すだけにして、
/// X・Qiita・GitHub などの見た目はテーマの CSS が `data-provider`（`x`・`qiita`・`github`）や
/// `data-host`（`x.com`）で分ける。外部への通信はしない
fn bare_url_card(text: &str) -> Option<String> {
    let url = text.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    if rest.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    let host = host.to_ascii_lowercase();
    let valid_host = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !valid_host || host.starts_with('.') || host.ends_with('.') {
        return None;
    }
    let site = host.strip_prefix("www.").unwrap_or(&host);
    // 末尾のドメイン（`.com`・`.dev`）の 1 つ前のラベル（`qiita.com` → `qiita`）
    let labels: Vec<&str> = site.split('.').collect();
    let provider = if labels.len() >= 2 {
        labels[labels.len() - 2]
    } else {
        labels[0]
    };
    // 表示するパスは、クエリとフラグメントを除いて 80 文字まで
    let path = tail.split(['?', '#']).next().unwrap_or("");
    let path = if path == "/" { "" } else { path };
    let shown: String = if path.chars().count() > 80 {
        path.chars().take(80).chain("…".chars()).collect()
    } else {
        path.to_string()
    };
    let path_html = if shown.is_empty() {
        String::new()
    } else {
        format!(
            "<span class=\"aegis-linkcard-path\">{}</span>",
            escape_html(&shown)
        )
    };
    Some(format!(
        "<p class=\"aegis-linkcard\" data-provider=\"{}\"><a href=\"{}\" data-host=\"{}\"><span class=\"aegis-linkcard-site\">{}</span>{}</a></p>\n",
        escape_html(provider),
        escape_html(url),
        escape_html(site),
        escape_html(site),
        path_html
    ))
}

/// 空行で区切ったテキストを段落（インライン書式つき）にする
fn render_paragraphs(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let mut html = String::new();
    for para in normalized.split("\n\n") {
        let para = para.trim();
        if !para.is_empty() {
            html.push_str(&format!("<p>{}</p>\n", render_inline(para)));
        }
    }
    html
}

/// 表（`core/table`）。`attributes.rows` は文字列の配列の配列（1 行目が見出し行。`header: false` で見出し行なし）、
/// `attributes.align` は列ごとの `"left"` / `"center"` / `"right"`（`null` は指定なし）
fn render_table(node: &BlockNode) -> String {
    let rows: Vec<Vec<String>> = node
        .attributes
        .get("rows")
        .and_then(|v| v.as_array())
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|cells| {
                            cells
                                .iter()
                                .map(|c| match c {
                                    serde_json::Value::String(s) => s.clone(),
                                    serde_json::Value::Null => String::new(),
                                    other => other.to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return String::new();
    }
    let header = node
        .attributes
        .get("header")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let align: Vec<Option<&str>> = (0..columns)
        .map(|i| {
            node.attributes
                .get("align")
                .and_then(|v| v.get(i))
                .and_then(|v| v.as_str())
                .filter(|a| matches!(*a, "left" | "center" | "right"))
        })
        .collect();

    let row_html = |row: &[String], tag: &str| {
        let mut html = String::from("<tr>");
        for (i, a) in align.iter().enumerate() {
            let cell = row.get(i).map(String::as_str).unwrap_or("");
            let style = a
                .map(|a| format!(" class=\"aegis-ta-{}\"", a))
                .unwrap_or_default();
            html.push_str(&format!("<{tag}{style}>{}</{tag}>", render_inline(cell)));
        }
        html.push_str("</tr>\n");
        html
    };

    let mut html = String::from("<div class=\"aegis-table\"><table>\n");
    let mut body = rows.as_slice();
    if header {
        html.push_str("<thead>\n");
        html.push_str(&row_html(&rows[0], "th"));
        html.push_str("</thead>\n");
        body = &rows[1..];
    }
    if !body.is_empty() {
        html.push_str("<tbody>\n");
        for row in body {
            html.push_str(&row_html(row, "td"));
        }
        html.push_str("</tbody>\n");
    }
    html.push_str("</table></div>\n");
    html
}

/// 目次（`core/toc`）。文書の見出し（H2 〜 `attributes.maxLevel`、既定 H3）を入れ子のリストにする。
/// リンク先は見出しの `id`（保存時に `HeadingIdTransformer` が付ける）
fn render_toc(node: &BlockNode, document: &[BlockNode]) -> String {
    let max_level = node
        .attributes
        .get("maxLevel")
        .and_then(|v| v.as_u64())
        .unwrap_or(3)
        .clamp(2, 6);
    let entries: Vec<(u64, Option<&str>, String)> = document
        .iter()
        .filter(|n| n.name == "core/heading")
        .filter_map(|n| {
            let level = n
                .attributes
                .get("level")
                .and_then(|v| v.as_u64())
                .unwrap_or(2);
            let text = plain_text(n.text.as_deref().unwrap_or_default());
            let text = text.trim();
            ((2..=max_level).contains(&level) && !text.is_empty()).then(|| {
                let id = n.attributes.get("id").and_then(|v| v.as_str());
                (level, id, text.to_string())
            })
        })
        .collect();
    if entries.is_empty() {
        return String::new();
    }

    let base = entries.iter().map(|e| e.0).min().unwrap_or(2);
    let mut list = String::from("<ol>");
    let mut depth = 0u64;
    let mut open_item = false;
    for (level, id, text) in &entries {
        // 1 段ずつしか深くしない（H2 の次の H4 は H3 の位置に）
        let mut target = (level - base).min(depth + 1);
        if !open_item {
            target = target.min(depth);
        }
        if target > depth {
            list.push_str("<ol>");
            depth = target;
        } else {
            if open_item {
                list.push_str("</li>");
            }
            while depth > target {
                list.push_str("</ol></li>");
                depth -= 1;
            }
        }
        match id {
            Some(id) => list.push_str(&format!(
                "<li><a href=\"#{}\">{}</a>",
                escape_html(id),
                escape_html(text)
            )),
            None => list.push_str(&format!("<li>{}", escape_html(text))),
        }
        open_item = true;
    }
    if open_item {
        list.push_str("</li>");
    }
    while depth > 0 {
        list.push_str("</ol></li>");
        depth -= 1;
    }
    list.push_str("</ol>");

    let title = attr_str(node, "title");
    let label = escape_html(title.unwrap_or("Contents"));
    let heading = title
        .map(|t| format!("<p class=\"aegis-toc-title\">{}</p>", escape_html(t)))
        .unwrap_or_default();
    format!("<nav class=\"aegis-toc\" aria-label=\"{label}\">{heading}{list}</nav>\n")
}

pub struct HtmlRenderer;

impl HtmlRenderer {
    pub fn render_nodes(nodes: &[BlockNode]) -> String {
        Self::render_nodes_with(nodes, &std::collections::HashMap::new())
    }

    /// [`HtmlRenderer::render_nodes`], but outputs the given HTML for the top-level blocks at those
    /// positions (HTML the caller already made safe, e.g. a plugin's custom block). The other
    /// blocks, the table of contents included, still see the whole document
    pub fn render_nodes_with(
        nodes: &[BlockNode],
        prerendered: &std::collections::HashMap<usize, String>,
    ) -> String {
        // 脚注の定義（`core/footnote`）があれば、番号付けの文脈を描画の間だけ有効にする
        let definitions = nodes
            .iter()
            .filter(|n| n.name == "core/footnote")
            .map(|n| {
                (
                    attr_str(n, "label").unwrap_or_default().to_string(),
                    n.text.clone().unwrap_or_default(),
                )
            })
            .collect();
        let footnotes = crate::footnote::begin(definitions);
        let mut html = String::new();
        for (i, node) in nodes.iter().enumerate() {
            if let Some(done) = prerendered.get(&i) {
                html.push_str(done);
                continue;
            }
            // 目次は文書全体の見出しから作るので、ここで描画する
            if node.name == "core/toc" {
                html.push_str(&render_toc(node, nodes));
            } else {
                html.push_str(&Self::render_node(node));
            }
        }
        // 注釈は文書の末尾にまとめる（参照の順に番号を振り終えてから）
        if footnotes.is_some() {
            html.push_str(&crate::footnote::section());
        }
        html
    }

    pub fn render_node(node: &BlockNode) -> String {
        match node.name.as_str() {
            "core/paragraph" => {
                if let Some(card) = node.text.as_deref().and_then(bare_url_card) {
                    return card;
                }
                let inner = node.text.as_deref().map(render_inline).unwrap_or_default();
                format!("<p>{}</p>\n", inner)
            }
            "core/heading" => {
                let level = node
                    .attributes
                    .get("level")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(2)
                    .clamp(1, 6);
                let id_attr = node
                    .attributes
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|id| format!(" id=\"{}\"", escape_html(id)))
                    .unwrap_or_default();
                let inner = node.text.as_deref().map(render_inline).unwrap_or_default();
                format!("<h{level}{id_attr}>{inner}</h{level}>\n")
            }
            "core/code" => {
                let lang = node
                    .attributes
                    .get("language")
                    .and_then(|v| v.as_str())
                    .unwrap_or("text");
                let inner = node.text.as_deref().map(escape_html).unwrap_or_default();
                // The file name goes to `data-filename`; showing it is up to the theme or a plugin
                let filename = node
                    .attributes
                    .get("filename")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(|v| {
                        let v: String = v.chars().take(MAX_FILENAME_CHARS).collect();
                        format!(" data-filename=\"{}\"", escape_html(&v))
                    })
                    .unwrap_or_default();
                format!(
                    "<pre{}><code class=\"language-{}\">{}</code></pre>\n",
                    filename,
                    escape_html(lang),
                    inner
                )
            }
            "core/image" => {
                let src = node
                    .attributes
                    .get("src")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                // 画像未選択のブロックは出力しない（`<img src="">` は壊れた画像表示と現在ページへの再リクエストになる）
                if src.trim().is_empty() {
                    return String::new();
                }
                let alt = node
                    .attributes
                    .get("alt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                format!(
                    "<figure><img src=\"{}\" alt=\"{}\" loading=\"lazy\" /></figure>\n",
                    escape_html(src),
                    escape_html(alt)
                )
            }
            "core/list" => {
                let ordered = node
                    .attributes
                    .get("ordered")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let tag = if ordered { "ol" } else { "ul" };
                let mut children_html = String::new();
                for child in &node.children {
                    children_html.push_str(&Self::render_node(child));
                }
                // GFM のタスクリストと同じクラス名（`contains-task-list` / `task-list-item`）
                let class = if node.children.iter().any(|c| task_state(c).is_some()) {
                    " class=\"contains-task-list\""
                } else {
                    ""
                };
                format!("<{tag}{class}>\n{children_html}</{tag}>\n")
            }
            "core/list-item" => {
                let inner = node.text.as_deref().map(render_inline).unwrap_or_default();
                match task_state(node) {
                    Some(checked) => format!(
                        "<li class=\"task-list-item\"><input type=\"checkbox\" disabled{}> {}</li>\n",
                        if checked { " checked" } else { "" },
                        inner
                    ),
                    None => format!("<li>{}</li>\n", inner),
                }
            }
            "core/table" => render_table(node),
            // 文書の中にない目次（render_node を直接呼んだとき）は見出しが無いので出さない
            "core/toc" => render_toc(node, &[]),
            // 定義は文書の末尾にまとめて出す（`render_nodes_with`）
            "core/footnote" => String::new(),
            // 「ここから先は会員向け」の区切り。読める閲覧者には何も出さない（区切りの扱いは `public_blocks`）
            "core/paywall" => String::new(),
            "core/quote" => {
                let body = render_paragraphs(node.text.as_deref().unwrap_or_default());
                if body.is_empty() {
                    return String::new();
                }
                match attr_str(node, "cite") {
                    Some(cite) => format!(
                        "<figure class=\"aegis-quote\"><blockquote>\n{body}</blockquote><figcaption>{}</figcaption></figure>\n",
                        render_inline(cite)
                    ),
                    None => format!("<blockquote>\n{body}</blockquote>\n"),
                }
            }
            "core/separator" => "<hr>\n".to_string(),
            // 折りたたみ（Q&A・詳細）。`attributes.summary` が見出し、`attributes.open` で最初から開く
            "core/details" => {
                let body = render_paragraphs(node.text.as_deref().unwrap_or_default());
                let summary = attr_str(node, "summary");
                if summary.is_none() && body.is_empty() {
                    return String::new();
                }
                let open = node
                    .attributes
                    .get("open")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                format!(
                    "<details class=\"aegis-details\"{}><summary>{}</summary>\n<div class=\"aegis-details-body\">\n{body}</div></details>\n",
                    if open { " open" } else { "" },
                    render_inline(summary.unwrap_or("Details"))
                )
            }
            "core/callout" => {
                let variant = attr_str(node, "variant")
                    .filter(|v| CALLOUT_VARIANTS.contains(v))
                    .unwrap_or("note");
                let title = attr_str(node, "title")
                    .map(|t| {
                        format!(
                            "<p class=\"aegis-callout-title\">{}</p>\n",
                            render_inline(t)
                        )
                    })
                    .unwrap_or_default();
                let body = render_paragraphs(node.text.as_deref().unwrap_or_default());
                if title.is_empty() && body.is_empty() {
                    return String::new();
                }
                format!(
                    "<aside class=\"aegis-callout aegis-callout-{variant}\" role=\"note\">\n{title}{body}</aside>\n"
                )
            }
            "core/html" => {
                let inner = node.text.as_deref().unwrap_or_default();
                if inner.trim().is_empty() {
                    return String::new();
                }
                let mode = node
                    .attributes
                    .get("mode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("sanitized");
                match mode {
                    "sandbox" => render_sandboxed_html(inner),
                    _ => {
                        let clean = sanitize_html_fragment(inner);
                        if clean.trim().is_empty() {
                            String::new()
                        } else {
                            format!("{}\n", clean)
                        }
                    }
                }
            }
            _ => {
                // カスタム要素（Web Component）として出す。"acme/widget" は <acme-widget>。
                // タグ名にできるのは妥当なカスタム要素名だけ。`script` や空白・`>` を含む名前を
                // そのままタグにすると、任意の要素・属性を差し込めてしまう
                let mut children_html = String::new();
                for child in &node.children {
                    children_html.push_str(&Self::render_node(child));
                }
                let text = node.text.as_deref().map(escape_html).unwrap_or_default();
                match custom_element_tag(&node.name) {
                    Some(tag) => format!("<{tag}>{text}{children_html}</{tag}>\n"),
                    // タグにできない名前は囲まずに中身だけを出す
                    None if text.is_empty() => children_html,
                    None => format!("{text}\n{children_html}"),
                }
            }
        }
    }
}

/// Extracts all `href` URLs from `<a>` tags in an HTML document.
/// Skips empty links, fragments (`#`), `javascript:`, `mailto:`, and `tel:` schemes.
pub fn extract_links(html: &str) -> Vec<String> {
    let mut links = Vec::new();
    let settings = Settings::new().append_element_content_handler(element!("a[href]", |el| {
        if let Some(href) = el.get_attribute("href") {
            let trimmed = href.trim();
            if !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && !trimmed.starts_with("javascript:")
                && !trimmed.starts_with("mailto:")
                && !trimmed.starts_with("tel:")
            {
                links.push(trimmed.to_string());
            }
        }
        Ok(())
    }));
    let mut rewriter = HtmlRewriter::new(settings, |_c: &[u8]| {});
    let _ = rewriter.write(html.as_bytes());
    let _ = rewriter.end();
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(src: &str) -> BlockNode {
        let mut node = BlockNode::new("core/image");
        node.attributes = serde_json::json!({ "src": src, "alt": "A \"quoted\" alt" });
        node
    }

    fn paragraph(text: &str) -> String {
        let mut node = BlockNode::new("core/paragraph");
        node.text = Some(text.to_string());
        HtmlRenderer::render_nodes(&[node])
    }

    #[test]
    fn test_a_paragraph_of_only_a_url_becomes_a_link_card() {
        assert_eq!(
            paragraph("https://x.com/aegiscms/status/123?s=20"),
            "<p class=\"aegis-linkcard\" data-provider=\"x\"><a href=\"https://x.com/aegiscms/status/123?s=20\" data-host=\"x.com\"><span class=\"aegis-linkcard-site\">x.com</span><span class=\"aegis-linkcard-path\">/aegiscms/status/123</span></a></p>\n"
        );
        let qiita = paragraph(" https://www.qiita.com/user/items/abc ");
        assert!(qiita.contains("data-provider=\"qiita\""), "{qiita}");
        assert!(qiita.contains("data-host=\"qiita.com\""), "{qiita}");
        // ルートだけの URL はパスを出さない
        assert!(!paragraph("https://github.com/").contains("aegis-linkcard-path"));
        assert!(!paragraph("https://localhost").contains("aegis-linkcard-path"));
        // 長いパスは切る
        let long = paragraph(&format!("https://zenn.dev/{}", "a".repeat(200)));
        assert!(long.contains('…'), "{long}");
    }

    #[test]
    fn test_other_paragraphs_are_not_link_cards() {
        for text in [
            "see https://x.com/a",
            "https://x.com/a and more",
            "https://x.com/a\nhttps://x.com/b",
            "[docs](https://x.com/a)",
            "ftp://x.com/a",
            "https://",
            "https://user@evil.example/a",
            "https://exa\"mple.com/a",
            "http://ex ample.com",
        ] {
            assert!(!paragraph(text).contains("aegis-linkcard"), "{text}");
        }
        assert_eq!(paragraph("plain"), "<p>plain</p>\n");
    }

    #[test]
    fn test_code_block_filename_is_written_escaped_and_limited() {
        let code = |filename: serde_json::Value| {
            let mut node = BlockNode::code("rust", "fn main() {}");
            node.attributes = serde_json::json!({ "language": "rust", "filename": filename });
            HtmlRenderer::render_nodes(&[node])
        };
        assert_eq!(
            code(serde_json::json!(" src/main.rs ")),
            "<pre data-filename=\"src/main.rs\"><code class=\"language-rust\">fn main() {}</code></pre>\n"
        );
        assert!(code(serde_json::json!("\"><script>"))
            .contains("data-filename=\"&quot;&gt;&lt;script&gt;\""));
        let long = code(serde_json::json!("a".repeat(500)));
        assert!(long.contains(&format!(
            "data-filename=\"{}\"",
            "a".repeat(MAX_FILENAME_CHARS)
        )));
        // empty or not a string: no attribute
        for value in [
            serde_json::json!(""),
            serde_json::json!("  "),
            serde_json::json!(5),
        ] {
            assert!(code(value).starts_with("<pre><code"));
        }
    }

    #[test]
    fn test_image_block_renders_a_figure() {
        assert_eq!(
            HtmlRenderer::render_nodes(&[image("/uploads/a.png")]),
            "<figure><img src=\"/uploads/a.png\" alt=\"A &quot;quoted&quot; alt\" loading=\"lazy\" /></figure>\n"
        );
    }

    #[test]
    fn test_image_block_without_src_renders_nothing() {
        assert_eq!(HtmlRenderer::render_nodes(&[image("")]), "");
        assert_eq!(HtmlRenderer::render_nodes(&[image("  ")]), "");
    }

    #[test]
    fn test_core_html_block_renders_raw_html() {
        let mut node = BlockNode::new("core/html");
        node.text = Some("<div class=\"custom-banner\"><p>Hello Custom HTML</p></div>".to_string());
        assert_eq!(
            HtmlRenderer::render_nodes(&[node]),
            "<div class=\"custom-banner\"><p>Hello Custom HTML</p></div>\n"
        );

        let mut empty_node = BlockNode::new("core/html");
        empty_node.text = Some("   ".to_string());
        assert_eq!(HtmlRenderer::render_nodes(&[empty_node]), "");
    }

    #[test]
    fn test_core_html_sanitized_mode_strips_scripts_and_events() {
        let mut node = BlockNode::new("core/html");
        node.text = Some(
            r#"<div class="banner" onclick="alert(1)"><p>Safe</p><script>window.evil=true</script><a href="javascript:alert(2)">Bad Link</a><a href="/good">Good</a></div>"#.to_string(),
        );
        let rendered = HtmlRenderer::render_nodes(&[node]);
        assert_eq!(
            rendered,
            "<div class=\"banner\"><p>Safe</p><a>Bad Link</a><a href=\"/good\">Good</a></div>\n"
        );
    }

    #[test]
    fn test_core_html_sandbox_mode_renders_isolated_iframe() {
        let mut node = BlockNode::new("core/html").with_attr("mode", "sandbox");
        node.text = Some("<div id=\"app\"></div><script>console.log('ok')</script>".to_string());
        let rendered = HtmlRenderer::render_nodes(&[node]);
        assert!(rendered.contains("<iframe class=\"aegis-html-sandbox\""));
        assert!(rendered.contains("sandbox=\"allow-scripts allow-forms allow-popups\""));
        assert!(!rendered.contains("allow-same-origin"));
        assert!(rendered.contains("&lt;script&gt;console.log(&#x27;ok&#x27;)&lt;/script&gt;"));
    }
    fn heading(level: u8, text: &str, id: Option<&str>) -> BlockNode {
        let node = BlockNode::heading(level, text);
        match id {
            Some(id) => node.with_attr("id", id),
            None => node,
        }
    }

    #[test]
    fn test_inline_formatting_in_text_blocks() {
        let list = BlockNode::new("core/list").with_child({
            let mut item = BlockNode::new("core/list-item");
            item.text = Some("see [docs](/docs)".to_string());
            item
        });
        let html = HtmlRenderer::render_nodes(&[
            BlockNode::paragraph("a **b** <i>"),
            heading(2, "Use `cargo`", Some("use-cargo")),
            list,
        ]);
        assert!(
            html.contains("<p>a <strong>b</strong> &lt;i&gt;</p>"),
            "{}",
            html
        );
        assert!(html.contains("<h2 id=\"use-cargo\">Use <code>cargo</code></h2>"));
        assert!(html.contains("<li>see <a href=\"/docs\">docs</a></li>"));
    }

    #[test]
    fn test_task_list() {
        let item = |text: &str, checked: Option<bool>| {
            let mut item = BlockNode::new("core/list-item");
            item.text = Some(text.to_string());
            match checked {
                Some(c) => item.with_attr("checked", c),
                None => item,
            }
        };
        let list = BlockNode::new("core/list")
            .with_child(item("done **x**", Some(true)))
            .with_child(item("todo", Some(false)));
        let html = HtmlRenderer::render_nodes(&[list]);
        assert!(
            html.starts_with("<ul class=\"contains-task-list\">"),
            "{html}"
        );
        assert!(html.contains(
            "<li class=\"task-list-item\"><input type=\"checkbox\" disabled checked> done <strong>x</strong></li>"
        ));
        assert!(html
            .contains("<li class=\"task-list-item\"><input type=\"checkbox\" disabled> todo</li>"));

        // `checked` の無い項目だけの一覧は今までどおり
        let plain =
            HtmlRenderer::render_nodes(&[BlockNode::new("core/list").with_child(item("a", None))]);
        assert_eq!(plain, "<ul>\n<li>a</li>\n</ul>\n");
    }

    fn footnote(label: &str, text: &str) -> BlockNode {
        let mut node = BlockNode::new("core/footnote").with_attr("label", label);
        node.text = Some(text.to_string());
        node
    }

    #[test]
    fn test_footnotes_follow_githubs_numbering() {
        let html = HtmlRenderer::render_nodes(&[
            BlockNode::paragraph("Text[^b] and again[^a] and[^b] and[^nope]."),
            footnote("a", "Note **A**."),
            footnote("b", "Note B."),
            footnote("c", "Unreferenced."),
            BlockNode::paragraph("After."),
        ]);
        // 番号は最初に参照された順（b → 1、a → 2）。同じ脚注は同じ番号
        let refs: Vec<&str> = html
            .match_indices("role=\"doc-noteref\">")
            .map(|(i, m)| &html[i + m.len()..i + m.len() + 1])
            .collect();
        assert_eq!(refs, ["1", "2", "1"], "{html}");
        // 定義の無い参照は文字のまま、参照されない定義は出さない
        assert!(html.contains("and[^nope]."));
        assert!(!html.contains("Unreferenced"));
        // 定義の位置には何も出さず、注釈は末尾に番号順
        assert!(html.contains(
            "<p>After.</p>
<section class=\"aegis-footnotes\" role=\"doc-endnotes\">"
        ));
        let b = html.find("Note B.").unwrap();
        let a = html.find("Note <strong>A</strong>.").unwrap();
        assert!(b < a);
        // 2 回参照した b には戻りリンクが 2 つ（`↩` と `↩²`）
        assert_eq!(html.matches("doc-backlink").count(), 3);
        assert!(html.contains("↩<sup>2</sup>"));
        // ref の id は 2 回目から番号が付き、戻りリンクと対応する
        assert!(html.contains("id=\"fnref-b-"));
        assert!(html.contains("id=\"fnref-b-2-"));
    }

    #[test]
    fn test_footnote_ids_depend_on_the_definitions() {
        let doc = |text: &str| {
            HtmlRenderer::render_nodes(&[BlockNode::paragraph("x[^1]"), footnote("1", text)])
        };
        let id = |html: &str| {
            let start = html.find("<li id=\"").unwrap() + 8;
            html[start..start + html[start..].find('"').unwrap()].to_string()
        };
        assert_eq!(id(&doc("same")), id(&doc("same")));
        assert_ne!(id(&doc("one")), id(&doc("two")));
        assert!(id(&doc("one")).starts_with("fn-1-"));
    }

    #[test]
    fn test_footnotes_inside_footnotes_and_without_definitions() {
        let html = HtmlRenderer::render_nodes(&[
            BlockNode::paragraph("a[^1]"),
            footnote("1", "see also[^2]"),
            footnote("2", "Second"),
        ]);
        assert!(
            html.contains("see also<sup class=\"aegis-fnref\">"),
            "{html}"
        );
        assert!(html.contains("Second"));
        // 後の注釈から前の脚注を参照しても、前の脚注の戻りリンクが増える
        let back = HtmlRenderer::render_nodes(&[
            BlockNode::paragraph("a[^1] b[^2]"),
            footnote("1", "First"),
            footnote("2", "Second, see[^1]"),
        ]);
        assert_eq!(back.matches("doc-backlink").count(), 3, "{back}");
        // 定義の無い文書や 1 つのブロックだけの描画では、参照は文字のまま
        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::paragraph("a[^1]")]),
            "<p>a[^1]</p>
"
        );
        assert_eq!(HtmlRenderer::render_node(&footnote("1", "x")), "");
        // 不正なラベルの定義は無視する
        let bad =
            HtmlRenderer::render_nodes(&[BlockNode::paragraph("a[^x y]"), footnote("x y", "no")]);
        assert_eq!(
            bad,
            "<p>a[^x y]</p>
"
        );
    }

    #[test]
    fn test_table_block() {
        let table = BlockNode::new("core/table")
            .with_attr(
                "rows",
                serde_json::json!([["Name", "Price"], ["**Beans**", "1,200"], ["Short"]]),
            )
            .with_attr("align", serde_json::json!([null, "right"]));
        assert_eq!(
            HtmlRenderer::render_nodes(std::slice::from_ref(&table)),
            "<div class=\"aegis-table\"><table>\n<thead>\n<tr><th>Name</th><th class=\"aegis-ta-right\">Price</th></tr>\n</thead>\n<tbody>\n<tr><td><strong>Beans</strong></td><td class=\"aegis-ta-right\">1,200</td></tr>\n<tr><td>Short</td><td class=\"aegis-ta-right\"></td></tr>\n</tbody>\n</table></div>\n"
        );

        let no_header = table
            .with_attr("header", false)
            .with_attr("align", serde_json::json!(["\" onclick=\"x"]));
        let html = HtmlRenderer::render_nodes(&[no_header]);
        assert!(
            !html.contains("<thead>") && html.contains("<td>Name</td>"),
            "{}",
            html
        );
        assert!(!html.contains("onclick"));

        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::new("core/table")]),
            ""
        );
    }

    #[test]
    fn test_toc_block_nests_the_document_headings() {
        let blocks = vec![
            BlockNode::new("core/toc").with_attr("title", "目次"),
            heading(1, "Page title", Some("page-title")),
            heading(2, "Install", Some("install")),
            heading(3, "With **Docker**", Some("with-docker")),
            heading(4, "Too deep", Some("too-deep")),
            heading(2, "Use <it>", Some("use")),
            heading(3, "No id", None),
        ];
        let html = HtmlRenderer::render_nodes(&blocks);
        assert!(
            html.starts_with("<nav class=\"aegis-toc\" aria-label=\"目次\"><p class=\"aegis-toc-title\">目次</p><ol><li><a href=\"#install\">Install</a><ol><li><a href=\"#with-docker\">With Docker</a></li></ol></li><li><a href=\"#use\">Use &lt;it&gt;</a><ol><li>No id</li></ol></li></ol></nav>\n"),
            "{}",
            html
        );

        // maxLevel、見出しが深いところから始まる文書、見出しが無い文書
        let deep = vec![
            BlockNode::new("core/toc").with_attr("maxLevel", 4),
            heading(3, "C", Some("c")),
            heading(2, "B", Some("b")),
            heading(4, "D", Some("d")),
        ];
        let html = HtmlRenderer::render_nodes(&deep);
        assert!(
            html.contains("aria-label=\"Contents\"><ol><li><a href=\"#c\">C</a></li><li><a href=\"#b\">B</a><ol><li><a href=\"#d\">D</a></li></ol></li></ol>"),
            "{}",
            html
        );
        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::new("core/toc")]),
            ""
        );
    }

    #[test]
    fn test_quote_separator_and_callout_blocks() {
        let mut quote = BlockNode::new("core/quote");
        quote.text = Some("First *line*\n\nSecond".to_string());
        assert_eq!(
            HtmlRenderer::render_nodes(&[quote.clone()]),
            "<blockquote>\n<p>First <em>line</em></p>\n<p>Second</p>\n</blockquote>\n"
        );
        let cited = HtmlRenderer::render_nodes(&[quote.with_attr("cite", "Ada <L>")]);
        assert!(cited.starts_with("<figure class=\"aegis-quote\"><blockquote>"));
        assert!(cited.contains("<figcaption>Ada &lt;L&gt;</figcaption>"));

        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::new("core/separator")]),
            "<hr>\n"
        );

        let mut callout = BlockNode::new("core/callout")
            .with_attr("variant", "warning")
            .with_attr("title", "Back up first");
        callout.text = Some("Run `task backup`.".to_string());
        assert_eq!(
            HtmlRenderer::render_nodes(&[callout.clone()]),
            "<aside class=\"aegis-callout aegis-callout-warning\" role=\"note\">\n<p class=\"aegis-callout-title\">Back up first</p>\n<p>Run <code>task backup</code>.</p>\n</aside>\n"
        );
        // 知らない種類は note に
        let html = HtmlRenderer::render_nodes(&[callout.with_attr("variant", "x\" onclick=\"y")]);
        assert!(html.contains("aegis-callout-note") && !html.contains("onclick"));
        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::new("core/callout")]),
            ""
        );
    }

    #[test]
    fn test_frames_are_held_back_until_consent() {
        let html = r#"<div><iframe src="https://player.vimeo.com/video/1?dnt=1&amp;h=a" title="V"></iframe><iframe src="https://www.openstreetmap.org/export/embed.html" title="M"></iframe><iframe title="none"></iframe></div>"#;
        let (out, held) =
            hold_frames_for_consent(html, "marketing", &["WWW.openstreetmap.org".to_string()]);
        assert_eq!(held, 1);
        assert!(
            out.contains(r#"<iframe title="V" data-src="https://player.vimeo.com/video/1?dnt=1&amp;h=a" data-aegis-consent="marketing"></iframe>"#),
            "{}",
            out
        );
        // 除外したホスト・src の無い iframe はそのまま
        assert!(out.contains(
            r#"<iframe src="https://www.openstreetmap.org/export/embed.html" title="M"></iframe>"#
        ));
        assert!(out.contains(r#"<iframe title="none"></iframe>"#));
        // iframe が無ければ何も変えない
        assert_eq!(
            hold_frames_for_consent("<p>x</p>", "marketing", &[]),
            ("<p>x</p>".to_string(), 0)
        );
    }

    #[test]
    fn test_frames_are_kept_only_for_the_declared_hosts() {
        let domains = vec!["www.youtube-nocookie.com".to_string()];
        let html = sanitize_html_fragment_with_frames(
            r#"<div><iframe src="https://www.youtube-nocookie.com/embed/abc?start=3" title="T" allow="autoplay" allowfullscreen srcdoc="<script>x</script>" onload="x()" name="n" loading="lazy"></iframe></div>"#,
            &domains,
        );
        assert_eq!(
            html,
            r#"<div><iframe src="https://www.youtube-nocookie.com/embed/abc?start=3" title="T" allow="autoplay" allowfullscreen loading="lazy"></iframe></div>"#
        );

        for src in [
            "http://www.youtube-nocookie.com/embed/a",
            "https://evil.example/embed/a",
            "https://www.youtube-nocookie.com.evil.example/a",
            "https://www.youtube-nocookie.com@evil.example/a",
            "https://www.youtube-nocookie.com:8443/a",
            "//www.youtube-nocookie.com/embed/a",
            "javascript:alert(1)",
        ] {
            let html = sanitize_html_fragment_with_frames(
                &format!(r#"<p>a</p><iframe src="{}"></iframe>"#, src),
                &domains,
            );
            assert_eq!(html, "<p>a</p>", "{}", src);
        }
        // 宣言が無ければ今までどおりすべて取り除く
        assert_eq!(
            sanitize_html_fragment(
                r#"<iframe src="https://www.youtube-nocookie.com/embed/a"></iframe>"#
            ),
            ""
        );
        // スクリプトは許可したホストがあっても取り除く
        assert_eq!(
            sanitize_html_fragment_with_frames("<script>x</script><b>ok</b>", &domains),
            "<b>ok</b>"
        );
    }

    #[test]
    fn test_render_nodes_with_prerendered_blocks_keeps_the_toc() {
        let nodes = vec![
            BlockNode::new("core/toc"),
            BlockNode::new("my/block"),
            BlockNode::heading(2, "A").with_attr("id", "a"),
        ];
        let prerendered = std::collections::HashMap::from([(1, "<p>plugin</p>\n".to_string())]);
        let html = HtmlRenderer::render_nodes_with(&nodes, &prerendered);
        assert!(html.contains("href=\"#a\""), "{}", html);
        assert!(html.contains("<p>plugin</p>") && !html.contains("<my-block>"));
    }

    #[test]
    fn test_details_block() {
        let mut details = BlockNode::new("core/details").with_attr("summary", "Is it **free**?");
        details.text = Some("Yes.\n\nSee [the license](/license).".to_string());
        assert_eq!(
            HtmlRenderer::render_nodes(&[details.clone()]),
            "<details class=\"aegis-details\"><summary>Is it <strong>free</strong>?</summary>\n<div class=\"aegis-details-body\">\n<p>Yes.</p>\n<p>See <a href=\"/license\">the license</a>.</p>\n</div></details>\n"
        );
        let open = HtmlRenderer::render_nodes(&[details.with_attr("open", true)]);
        assert!(open.starts_with("<details class=\"aegis-details\" open><summary>"));

        // 見出しが無ければ「Details」、両方空なら何も出さない
        let mut untitled = BlockNode::new("core/details");
        untitled.text = Some("<b>body</b>".to_string());
        let html = HtmlRenderer::render_nodes(&[untitled]);
        assert!(html.contains("<summary>Details</summary>") && html.contains("&lt;b&gt;body"));
        assert_eq!(
            HtmlRenderer::render_nodes(&[BlockNode::new("core/details")]),
            ""
        );
    }

    #[test]
    fn test_extract_links() {
        let html = "<p>Visit <a href=\"https://example.com\">Example</a> or <a href=\"/articles/hello\">Hello</a>.</p><p><a href=\"#top\">Top</a> and <a href=\"mailto:info@example.com\">Email</a></p><p><a href=\"javascript:void(0)\">Noop</a></p>";
        let links = extract_links(html);
        assert_eq!(links, vec!["https://example.com", "/articles/hello"]);
    }

    /// 組み込みでないブロックは、妥当なカスタム要素名のときだけタグになる
    #[test]
    fn test_unknown_block_becomes_a_custom_element() {
        let mut node = BlockNode::new("acme/widget");
        node.text = Some("<b>hi</b>".to_string());
        assert_eq!(
            HtmlRenderer::render_nodes(&[node]),
            "<acme-widget>&lt;b&gt;hi&lt;/b&gt;</acme-widget>\n"
        );
    }

    /// ブロック名でタグ・属性を差し込めない（`script`・`img onerror`・`>` を含む名前など）
    #[test]
    fn test_block_name_cannot_inject_markup() {
        for name in [
            "script",
            "SCRIPT",
            "img src=x onerror=alert(1)",
            "x-a><script>alert(1)</script",
            "iframe",
            "font-face",
            "-leading-hyphen",
            "",
        ] {
            let mut node = BlockNode::new(name);
            node.text = Some("alert(1)".to_string());
            node.children
                .push(BlockNode::new("core/paragraph").with_child({
                    let mut text = BlockNode::new("core/text");
                    text.text = Some("child".to_string());
                    text
                }));
            let html = HtmlRenderer::render_nodes(&[node]);
            assert!(
                !html.to_ascii_lowercase().contains("<script"),
                "{name}: {html}"
            );
            assert!(
                !html.contains("<img") && !html.contains("<iframe") && !html.contains("<font-face"),
                "{name}: {html}"
            );
            // 中身は（エスケープされて）残る
            assert!(html.contains("alert(1)"), "{name}: {html}");
        }
    }
}

#[cfg(test)]
mod sanitizer_entity_tests {
    use super::*;

    /// 文字参照で隠した `javascript:` も、サニタイズで取り除く（ブラウザは解釈してから URL として扱う）
    #[test]
    fn test_entity_encoded_javascript_urls_are_removed() {
        for raw in [
            r#"<a href="&#106;avascript:alert(1)">x</a>"#,
            r#"<a href="&#0000106avascript:alert(1)">x</a>"#,
            r#"<a href="&#x6A;avascript:alert(1)">x</a>"#,
            r#"<a href="&#X6a;avascript:alert(1)">x</a>"#,
            r#"<a href="java&#x09;script:alert(1)">x</a>"#,
            r#"<a href="java&Tab;script:alert(1)">x</a>"#,
            r#"<a href="javascript&colon;alert(1)">x</a>"#,
            r#"<img src="&#106;avascript:1">"#,
            r#"<a href="&#100;ata:text/html,x">x</a>"#,
        ] {
            let out = sanitize_html_fragment(raw);
            assert!(
                !out.contains("href=") && !out.contains("src="),
                "{raw} -> {out}"
            );
        }
        // 普通の URL・文字参照を含む普通の URL はそのまま
        let ok = sanitize_html_fragment(r#"<a href="/search?a=1&amp;b=2">x</a>"#);
        assert!(ok.contains(r#"href="/search?a=1&amp;b=2""#), "{ok}");
        assert_eq!(decode_char_refs("a&unknown;b&"), "a&unknown;b&");
    }
}
