//! What every HTML page shares: document frame, theme and language switches.

use std::sync::OnceLock;

use regex::Regex;

use crate::dashboard::ui::{Copy2, text};
use crate::oauth::escape_html_attr;

const CSS: &str = include_str!("shell.css");
const JS: &str = include_str!("shell.js");

/// Sets theme and language before the first paint.
const INIT_SCRIPT: &str = r#"(function () {
  var root = document.documentElement;
  var dark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
  root.setAttribute('data-theme', localStorage.getItem('mcp-theme') || (dark ? 'dark' : 'light'));
  // The Indonesian address is always Indonesian; elsewhere the saved choice counts.
  root.lang = root.lang === 'id' ? 'id' : localStorage.getItem('mcp-lang') || 'en';
  root.setAttribute('data-lang', root.lang);
})();"#;

const SVG_SUN: &str = r#"<svg class="sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>"#;
const SVG_MOON: &str = r#"<svg class="moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const SVG_GLOBE: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const SVG_COPY: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#;
const SVG_GOOGLE: &str = r##"<svg width="17" height="17" viewBox="0 0 48 48" aria-hidden="true"><path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/><path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/><path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/><path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/></svg>"##;

/// A page that search engines may list. Pages without it are marked noindex.
pub(crate) struct Listing<'a> {
    pub base_url: &'a str,
    pub path: &'a str,
    pub description: &'a str,
    /// (language, path) of every version, this one included. Empty when there is one.
    pub versions: &'a [(&'a str, &'a str)],
}

fn listing_tags(title: &str, listing: Option<&Listing<'_>>) -> String {
    let Some(Listing {
        base_url,
        path,
        description,
        versions,
    }) = listing
    else {
        return r#"<meta name="robots" content="noindex" />"#.to_string();
    };
    let (base, title) = (escape_html_attr(base_url), escape_html_attr(title));
    let description = escape_html_attr(description);
    let mut tags = format!(
        r#"<meta name="description" content="{description}" />
  <link rel="canonical" href="{base}{path}" />
  <meta property="og:type" content="website" />
  <meta property="og:site_name" content="Personal MCP Hub" />
  <meta property="og:title" content="{title}" />
  <meta property="og:description" content="{description}" />
  <meta property="og:url" content="{base}{path}" />
  <meta property="og:image" content="{base}/og.png" />
  <meta property="og:image:width" content="1200" />
  <meta property="og:image:height" content="630" />
  <meta name="twitter:card" content="summary_large_image" />"#
    );
    for (lang, path) in *versions {
        tags.push_str(&format!(
            r#"<link rel="alternate" hreflang="{lang}" href="{base}{path}" />"#
        ));
    }
    tags
}

/// The same page with its Indonesian text in place, for readers without scripts.
pub(crate) fn in_indonesian(page: &str) -> String {
    static TEXT: OnceLock<Regex> = OnceLock::new();
    let text = TEXT.get_or_init(|| Regex::new(r#"(data-i18n-id="([^"]*)">)[^<]*<"#).unwrap());
    text.replace_all(page, "${1}${2}<")
        .replacen(r#"<html lang="en">"#, r#"<html lang="id">"#, 1)
}

/// Trusted HTML, except `title`. Escape user input before it gets here.
#[derive(Default)]
pub(crate) struct Document<'a> {
    pub title: &'a str,
    pub listing: Option<Listing<'a>>,
    pub head: &'a str,
    pub body: &'a str,
    pub script: &'a str,
}

pub(crate) fn document(doc: Document<'_>) -> String {
    let Document {
        title,
        listing,
        head,
        body,
        script,
    } = doc;
    let tags = listing_tags(title, listing.as_ref());
    let title = escape_html_attr(title);
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title}</title>
  {tags}
  <link rel="icon" href="/favicon.ico" />
  <link rel="apple-touch-icon" href="/icon.png" />
  <link rel="preload" href="/fonts/plus-jakarta-sans.woff2" as="font" type="font/woff2" crossorigin />
  <script>{INIT_SCRIPT}</script>
  <style>{CSS}</style>
  {head}
</head>
<body>
{body}
<script>{JS}</script>
<script>{script}</script>
</body>
</html>"#
    )
}

pub(crate) fn brand() -> &'static str {
    r#"<a class="brand" href="/"><img src="/icon.png" alt="" width="32" height="32" /><span>Personal MCP</span></a>"#
}

/// Language and theme buttons.
pub(crate) fn switches() -> String {
    format!(
        r#"<button id="lang-toggle" type="button" class="icon-btn" aria-label="Bahasa / Language">{SVG_GLOBE}<span id="lang-label">EN</span></button><button id="theme-toggle" type="button" class="icon-btn" aria-label="Tema / Theme">{SVG_SUN}{SVG_MOON}</button>"#
    )
}

/// `target` is the id of an input or a code block.
pub(crate) fn copy_button(target: &str) -> String {
    format!(
        r#"<button type="button" class="btn" data-copy="{target}">{SVG_COPY}{}</button>"#,
        text("span", "", ("Copy", "Salin"))
    )
}

pub(crate) fn google_button(url: &str) -> String {
    format!(
        r#"<a href="{}" class="btn wide">{SVG_GOOGLE}{}</a>"#,
        escape_html_attr(url),
        text("span", "", ("Continue with Google", "Lanjut dengan Google"))
    )
}

/// Switches between panels; the first one is shown.
pub(crate) fn segments(items: &[(&str, Copy2)]) -> String {
    let buttons: String = items
        .iter()
        .enumerate()
        .map(|(i, (panel, copy))| {
            let attrs = format!(
                r#"type="button" aria-controls="{panel}" aria-pressed="{}""#,
                i == 0
            );
            text("button", &attrs, *copy)
        })
        .collect();
    format!(r#"<div class="seg" role="group">{buttons}</div>"#)
}

pub(crate) fn error_box(message: Option<&str>) -> String {
    message
        .map(|m| {
            format!(
                r#"<div role="alert" class="notice notice-err">{}</div>"#,
                escape_html_attr(m)
            )
        })
        .unwrap_or_default()
}

/// A single centred card: sign in and consent.
pub(crate) fn card_page(title: &str, card: &str) -> String {
    let body = format!(
        r#"<main class="solo"><div class="solo-top">{}<div class="tools">{}</div></div><div class="box card rise">{card}</div></main>"#,
        brand(),
        switches(),
    );
    document(Document {
        title,
        body: &body,
        ..Default::default()
    })
}
