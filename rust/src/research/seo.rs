//! `audit_seo_page`: meta tags, JSON-LD, robots.txt and sitemap of one page.

use std::time::Duration;

use dom_query::Document;
use serde_json::{Map, Value, json};
use url::Url;

use super::{clip, collapse, str_arg};
use crate::services::security::{FetchError, FetchRequest, SafeResponse};
use crate::state::AppState;
use crate::tools::ToolCallResult;

const MAX_PAGE: usize = 1024 * 1024;
const MAX_ROBOTS: usize = 256 * 1024;
const MAX_SITEMAP: usize = 1024 * 1024;
/// The HTML tree builder is quadratic on deep nesting, so markup is cut here.
const MAX_TAGS: usize = 15_000;

async fn get(state: &AppState, url: &str, max_body: usize) -> Result<SafeResponse, FetchError> {
    let mut request = FetchRequest::get(url).header("accept", "text/html,application/xml,*/*");
    request.max_redirects = 5;
    request.max_body = max_body;
    request.timeout = Duration::from_secs(10);
    state.research.fetcher.fetch(request).await
}

fn bounded_markup(html: &str) -> (&str, bool) {
    match html.match_indices('<').nth(MAX_TAGS) {
        Some((end, _)) => (&html[..end], true),
        None => (html, false),
    }
}

pub(crate) async fn audit_seo_page(
    state: &AppState,
    args: &Value,
) -> Result<ToolCallResult, String> {
    let url = str_arg(args, "url").ok_or("Validasi gagal: url wajib diisi.")?;
    let _slot = tokio::time::timeout(
        Duration::from_secs(15),
        state.research.audit_slots.acquire(),
    )
    .await
    .map_err(|_| "Server sedang sibuk mengaudit halaman lain. Coba lagi sebentar.")?
    .map_err(|_| "Audit tidak tersedia.")?;

    let response = get(state, url, MAX_PAGE).await.map_err(|e| e.to_string())?;
    let status = response.status.as_u16();
    let final_url = response.final_url.clone();
    let header = |name: &str| {
        response
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| clip(v, 300))
    };
    let content_type = header("content-type").unwrap_or_default();
    let x_robots = header("x-robots-tag");
    let html = response.into_text().map_err(|e| e.to_string())?;
    if !content_type.is_empty() && !content_type.to_ascii_lowercase().contains("html") {
        return Err(format!(
            "URL ini bukan halaman HTML (content-type: {content_type}, HTTP {status})."
        ));
    }

    let mut issues = Vec::new();
    if status >= 400 {
        issues.push(format!("Halaman merespons HTTP {status}."));
    }
    // Parsing is CPU work and must not stall the async workers.
    let base = final_url.clone();
    let (mut report, mut issues) = tokio::task::spawn_blocking(move || {
        let (markup, truncated) = bounded_markup(&html);
        let mut report = analyse(markup, &base, &mut issues);
        report["analysis_truncated"] = truncated.into();
        (report, issues)
    })
    .await
    .map_err(|_| "Halaman tidak bisa dianalisis.")?;

    if let Some(value) = x_robots {
        if value.to_ascii_lowercase().contains("noindex") {
            issues.push("Header X-Robots-Tag berisi noindex.".into());
        }
        report["x_robots_tag"] = value.into();
    }

    let origin = final_url.origin().ascii_serialization();
    let (robots, sitemap_url) = robots_report(state, &origin, &final_url).await;
    if robots["blocks_this_path"] == true {
        issues.push("robots.txt memblokir path halaman ini untuk semua crawler.".into());
    }
    let sitemap_url = sitemap_url.unwrap_or_else(|| format!("{origin}/sitemap.xml"));
    let sitemap = sitemap_report(state, &sitemap_url).await;
    if sitemap["found"] == false {
        issues.push("Sitemap tidak ditemukan.".into());
    }

    report["url"] = clip(final_url.as_str(), 500).into();
    report["status"] = status.into();
    report["robots_txt"] = robots;
    report["sitemap"] = sitemap;
    report["issues"] = issues.into();
    Ok(ToolCallResult::json_pretty(&report))
}

fn analyse(html: &str, base: &Url, issues: &mut Vec<String>) -> Value {
    let doc = Document::from(html);
    let attr = |selector: &str, name: &str| {
        doc.select(selector)
            .iter()
            .find_map(|n| n.attr(name))
            .map(|v| clip(v.trim(), 300))
            .filter(|v| !v.is_empty())
    };
    let meta = |name: &str| attr(&format!(r#"meta[name="{name}" i]"#), "content");

    let title = doc
        .select("head title")
        .iter()
        .next()
        .map(|n| collapse(&n.text()))
        .filter(|t| !t.is_empty());
    let description = meta("description");
    let canonical = attr(r#"link[rel~="canonical" i]"#, "href")
        .map(|href| base.join(&href).map(String::from).unwrap_or(href));
    let viewport = meta("viewport");
    let robots = meta("robots");
    let lang = attr("html", "lang");
    let h1: Vec<String> = doc
        .select("h1")
        .iter()
        .take(200)
        .map(|n| clip(&collapse(&n.text()), 200))
        .collect();

    let tags = |prefix: &str| {
        let mut out = Map::new();
        for node in doc.select("meta").iter() {
            let Some(key) = node.attr("property").or_else(|| node.attr("name")) else {
                continue;
            };
            let key = key.to_ascii_lowercase();
            if key.starts_with(prefix) && out.len() < 15 {
                let content = node.attr("content").unwrap_or_default();
                out.entry(clip(&key, 60))
                    .or_insert_with(|| clip(&content, 300).into());
            }
        }
        out
    };
    let open_graph = tags("og:");
    let twitter = tags("twitter:");

    let (mut valid, mut invalid) = (0u32, 0u32);
    let (mut types, mut errors) = (Vec::<String>::new(), Vec::<String>::new());
    for node in doc
        .select(r#"script[type="application/ld+json" i]"#)
        .iter()
        .take(30)
    {
        match serde_json::from_str::<Value>(node.text().trim()) {
            Ok(data) => {
                valid += 1;
                collect_types(&data, &mut types);
                let has_context =
                    data.get("@context").is_some() || data[0].get("@context").is_some();
                if !has_context {
                    errors.push("Blok JSON-LD tanpa @context.".into());
                }
            }
            Err(e) => {
                invalid += 1;
                if errors.len() < 10 {
                    errors.push(format!(
                        "JSON tidak valid di baris {}, kolom {}.",
                        e.line(),
                        e.column()
                    ));
                }
            }
        }
    }

    let length = |v: &Option<String>| v.as_ref().map(|s| s.chars().count());
    match length(&title) {
        None => issues.push("Tag <title> tidak ada.".into()),
        Some(n) if !(10..=60).contains(&n) => {
            issues.push(format!("Panjang title {n} karakter (saran 10 sampai 60)."));
        }
        _ => {}
    }
    match length(&description) {
        None => issues.push("Meta description tidak ada.".into()),
        Some(n) if !(50..=160).contains(&n) => {
            issues.push(format!(
                "Panjang description {n} karakter (saran 50 sampai 160)."
            ));
        }
        _ => {}
    }
    for (missing, message) in [
        (canonical.is_none(), "Link canonical tidak ada."),
        (viewport.is_none(), "Meta viewport tidak ada."),
        (lang.is_none(), "Atribut lang pada <html> tidak ada."),
        (h1.is_empty(), "Heading H1 tidak ada."),
        (h1.len() > 1, "Ada lebih dari satu H1."),
        (!open_graph.contains_key("og:title"), "og:title tidak ada."),
        (!open_graph.contains_key("og:image"), "og:image tidak ada."),
        (
            !twitter.contains_key("twitter:card"),
            "twitter:card tidak ada.",
        ),
        (invalid > 0, "Ada JSON-LD yang tidak valid."),
        (
            robots
                .as_ref()
                .is_some_and(|r| r.to_ascii_lowercase().contains("noindex")),
            "Meta robots berisi noindex.",
        ),
    ] {
        if missing {
            issues.push(message.into());
        }
    }

    json!({
        "title": { "text": title.as_ref().map(|t| clip(t, 300)), "length": length(&title) },
        "description": { "text": description, "length": length(&description) },
        "canonical": canonical,
        "lang": lang,
        "viewport": viewport,
        "robots_meta": robots,
        "h1": { "count": h1.len(), "texts": h1.iter().take(5).collect::<Vec<_>>() },
        "open_graph": open_graph,
        "twitter": twitter,
        "json_ld": { "valid": valid, "invalid": invalid, "types": types, "errors": errors },
    })
}

/// `@type` names at the top level and inside `@graph`.
fn collect_types(data: &Value, out: &mut Vec<String>) {
    if let Some(list) = data.as_array() {
        list.iter().take(20).for_each(|v| collect_types(v, out));
        return;
    }
    let kinds = match &data["@type"] {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    for kind in kinds {
        if out.len() < 20 && !out.iter().any(|k| k == kind) {
            out.push(clip(kind, 60));
        }
    }
    if data["@graph"].is_array() {
        collect_types(&data["@graph"], out);
    }
}

/// The report plus the first sitemap the file names.
async fn robots_report(state: &AppState, origin: &str, page: &Url) -> (Value, Option<String>) {
    let response = match get(state, &format!("{origin}/robots.txt"), MAX_ROBOTS).await {
        Ok(r) => r,
        Err(e) => return (json!({ "error": e.to_string() }), None),
    };
    let status = response.status.as_u16();
    if status != 200 {
        return (json!({ "found": false, "status": status }), None);
    }
    let text = match response.into_text() {
        Ok(t) => t,
        Err(e) => return (json!({ "found": true, "error": e.to_string() }), None),
    };
    let sitemaps: Vec<String> = text
        .lines()
        .filter_map(|l| l.trim().split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("sitemap"))
        .map(|(_, v)| clip(v.trim(), 500))
        .take(5)
        .collect();
    let report = json!({
        "found": true,
        "status": status,
        "blocks_this_path": blocks_path(&text, page.path()),
        "sitemaps": sitemaps,
    });
    (report, sitemaps.first().cloned())
}

/// Longest matching rule of the `*` group. Wildcard rules are not evaluated.
fn blocks_path(robots: &str, path: &str) -> bool {
    let (mut applies, mut in_agents) = (false, false);
    let mut best = (0, false);
    for line in robots.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        if key == "user-agent" {
            applies = (in_agents && applies) || value == "*";
            in_agents = true;
            continue;
        }
        in_agents = false;
        let blocks = key == "disallow";
        if applies
            && (blocks || key == "allow")
            && !value.is_empty()
            && path.starts_with(value)
            && (value.len() > best.0 || (value.len() == best.0 && !blocks))
        {
            best = (value.len(), blocks);
        }
    }
    best.1
}

async fn sitemap_report(state: &AppState, url: &str) -> Value {
    let shown = clip(url, 500);
    let response = match get(state, url, MAX_SITEMAP).await {
        Ok(r) => r,
        Err(e) => return json!({ "url": shown, "error": e.to_string() }),
    };
    let status = response.status.as_u16();
    if status != 200 {
        return json!({ "url": shown, "found": false, "status": status });
    }
    match response.into_text() {
        Err(e) => json!({ "url": shown, "found": true, "note": e.to_string() }),
        Ok(xml) => {
            let index = xml.contains("<sitemapindex");
            let valid = index || xml.contains("<urlset");
            json!({
                "url": shown,
                "found": valid,
                "status": status,
                "kind": if index { "sitemapindex" } else if valid { "urlset" } else { "bukan sitemap XML" },
                "url_count": xml.matches("<loc>").count(),
            })
        }
    }
}
