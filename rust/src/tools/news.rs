use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use dom_smoothie::Readability;
use htmd::HtmlToMarkdown;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::services::security::{FetchError, FetchRequest, SafeFetcher, read_text_limited};
use crate::services::vault::get_user_vault_config;
use crate::state::AppState;
use crate::tools::ToolCallResult;

#[derive(Debug, Clone, Serialize)]
pub struct FeedItem {
    pub title: String,
    pub url: String,
    pub source: String,
    pub published_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
}

fn hn_query_for_topic(topic: &str) -> &'static str {
    match topic {
        "ai-llm" => r#"LLM OR "AI agent" OR OpenAI OR Anthropic OR Gemini OR MCP"#,
        "comfyui-genai" => r#"ComfyUI OR Stable Diffusion OR Flux OR "image generation" OR LoRA"#,
        "golang-laravel" => r#"Golang OR "Go 1." OR Laravel OR PHP"#,
        "cybersec" => "cybersecurity OR CVE OR vulnerability OR exploit OR pentest",
        "linux-infra" => "Linux OR Docker OR Kubernetes OR Nginx OR Caddy OR VPS",
        _ => "AI OR LLM OR Docker OR Linux OR Golang OR security",
    }
}

fn gh_query_for_topic(topic: &str) -> &'static str {
    match topic {
        "ai-llm" => "llm OR mcp OR ai-agent",
        "comfyui-genai" => "comfyui OR stable-diffusion",
        "golang-laravel" => "language:go OR laravel",
        "cybersec" => "security OR vulnerability",
        "linux-infra" => "docker OR self-hosted OR linux",
        _ => "stars:>50",
    }
}

async fn fetch_hacker_news(client: &reqwest::Client, topic: &str, limit: usize) -> Vec<FeedItem> {
    let q = urlencoding::encode(hn_query_for_topic(topic));
    let url = format!("https://hn.algolia.com/api/v1/search_by_date?query={q}&tags=story&hitsPerPage={limit}");
    let Ok(res) = client.get(&url).timeout(Duration::from_secs(10)).send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }

    #[derive(Deserialize)]
    struct HnResp {
        hits: Option<Vec<HnHit>>,
    }
    #[derive(Deserialize)]
    #[allow(non_snake_case)]
    struct HnHit {
        title: Option<String>,
        url: Option<String>,
        objectID: Option<String>,
        created_at: Option<String>,
        points: Option<i64>,
    }

    let Ok(data) = res.json::<HnResp>().await else {
        return Vec::new();
    };

    data.hits
        .unwrap_or_default()
        .into_iter()
        .filter_map(|hit| {
            let title = hit.title?;
            let item_url = hit.url.filter(|u| !u.is_empty()).unwrap_or_else(|| {
                format!(
                    "https://news.ycombinator.com/item?id={}",
                    hit.objectID.unwrap_or_default()
                )
            });
            Some(FeedItem {
                title,
                url: item_url,
                source: "Hacker News".to_string(),
                published_at: hit.created_at.unwrap_or_else(|| Utc::now().to_rfc3339()),
                score: Some(hit.points.unwrap_or(0)),
            })
        })
        .collect()
}

async fn fetch_github_trending(client: &reqwest::Client, topic: &str, limit: usize) -> Vec<FeedItem> {
    let since = (Utc::now() - ChronoDuration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    let q_raw = format!("{} created:>{since}", gh_query_for_topic(topic));
    let q = urlencoding::encode(&q_raw);
    let url = format!(
        "https://api.github.com/search/repositories?q={q}&sort=stars&order=desc&per_page={limit}"
    );
    let Ok(res) = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "personal-mcp-hub/1.0")
        .timeout(Duration::from_secs(10))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }

    #[derive(Deserialize)]
    struct GhResp {
        items: Option<Vec<GhRepo>>,
    }
    #[derive(Deserialize)]
    struct GhRepo {
        full_name: String,
        description: Option<String>,
        html_url: String,
        created_at: String,
        stargazers_count: i64,
    }

    let Ok(data) = res.json::<GhResp>().await else {
        return Vec::new();
    };

    data.items
        .unwrap_or_default()
        .into_iter()
        .map(|repo| {
            let title = match repo.description {
                Some(desc) if !desc.trim().is_empty() => format!("{} — {}", repo.full_name, desc),
                _ => repo.full_name,
            };
            FeedItem {
                title,
                url: repo.html_url,
                source: "GitHub".to_string(),
                published_at: repo.created_at,
                score: Some(repo.stargazers_count),
            }
        })
        .collect()
}

async fn fetch_arxiv_ai(client: &reqwest::Client, limit: usize) -> Vec<FeedItem> {
    let url = format!(
        "https://export.arxiv.org/api/query?search_query=cat:cs.AI+OR+cat:cs.CL&sortBy=submittedDate&sortOrder=descending&max_results={limit}"
    );
    let Ok(res) = client.get(&url).timeout(Duration::from_secs(10)).send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }
    let Ok(xml) = res.text().await else {
        return Vec::new();
    };

    static RE_ENTRY: OnceLock<Regex> = OnceLock::new();
    static RE_TITLE: OnceLock<Regex> = OnceLock::new();
    static RE_ID: OnceLock<Regex> = OnceLock::new();
    static RE_PUB: OnceLock<Regex> = OnceLock::new();
    static RE_WS: OnceLock<Regex> = OnceLock::new();

    let re_entry = RE_ENTRY.get_or_init(|| Regex::new(r"(?s)<entry>(.*?)</entry>").unwrap());
    let re_title = RE_TITLE.get_or_init(|| Regex::new(r"(?s)<title>(.*?)</title>").unwrap());
    let re_id = RE_ID.get_or_init(|| Regex::new(r"(?s)<id>(.*?)</id>").unwrap());
    let re_pub = RE_PUB.get_or_init(|| Regex::new(r"(?s)<published>(.*?)</published>").unwrap());
    let re_ws = RE_WS.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut items = Vec::new();
    for cap in re_entry.captures_iter(&xml) {
        let block = &cap[1];
        let title = re_title
            .captures(block)
            .map(|c| re_ws.replace_all(c[1].trim(), " ").into_owned());
        let link = re_id.captures(block).map(|c| c[1].trim().to_string());
        let published = re_pub.captures(block).map(|c| c[1].trim().to_string());
        if let (Some(t), Some(l)) = (title, link) {
            if !t.is_empty() && !l.is_empty() {
                items.push(FeedItem {
                    title: t,
                    url: l,
                    source: "ArXiv cs.AI/cs.CL".to_string(),
                    published_at: published.unwrap_or_else(|| Utc::now().to_rfc3339()),
                    score: None,
                });
            }
        }
    }
    items
}

pub async fn query_curated_tech_feed(state: &AppState, args: &Value) -> ToolCallResult {
    let topic = args.get("topic").and_then(|v| v.as_str()).unwrap_or("all");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, 25) as usize;

    let cache_key = format!("feed:{topic}:{limit}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let include_arxiv = topic == "ai-llm" || topic == "all";
    let (hn, gh, arxiv) = tokio::join!(
        fetch_hacker_news(&state.http, topic, limit),
        fetch_github_trending(&state.http, topic, limit.min(10)),
        async {
            if include_arxiv {
                fetch_arxiv_ai(&state.http, limit.min(5)).await
            } else {
                Vec::new()
            }
        }
    );

    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    for item in hn.into_iter().chain(gh).chain(arxiv) {
        if seen.insert(item.url.clone()) {
            merged.push(item);
            if merged.len() >= limit {
                break;
            }
        }
    }

    let payload = serde_json::to_string_pretty(&serde_json::json!({
        "topic": topic,
        "count": merged.len(),
        "items": merged,
    }))
    .unwrap_or_else(|_| "{}".to_string());

    if !merged.is_empty() {
        state
            .cache
            .set(cache_key, payload.clone(), Duration::from_secs(300));
    }

    ToolCallResult::text(payload)
}

/// Size cap for pages and feeds fetched from user-supplied URLs.
const MAX_DOCUMENT_BYTES: usize = 5 * 1024 * 1024;

async fn extract_with_readability(
    fetcher: &SafeFetcher,
    url: &str,
) -> Result<Option<(String, String)>, FetchError> {
    let mut request = FetchRequest::get(url)
        .header("user-agent", "Mozilla/5.0 (compatible; PersonalMcpHub/1.0)")
        .header("accept", "text/html,application/xhtml+xml");
    request.timeout = Duration::from_secs(15);
    request.max_body = MAX_DOCUMENT_BYTES;
    let res = fetcher.fetch(request).await?;

    if !res.status.is_success() {
        return Ok(None);
    }

    let content_type = res
        .headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = res.into_text()?;

    if !content_type.contains("html") {
        return Ok(Some((url.to_string(), body)));
    }

    let url_owned = url.to_string();
    let parsed = tokio::task::spawn_blocking(move || -> Option<(String, String)> {
        let mut reader = Readability::new(body, Some(&url_owned), None).ok()?;
        let article = reader.parse().ok()?;
        if article.text_content.trim().len() < 150 {
            return None;
        }
        let converter = HtmlToMarkdown::new();
        let md = converter.convert(&article.content.to_string()).ok()?;
        let title = if article.title.trim().is_empty() {
            url_owned
        } else {
            article.title
        };
        Some((title, md))
    })
    .await
    .unwrap_or(None);

    Ok(parsed)
}

/// `url` must already have passed the guard.
async fn extract_with_jina_reader(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let jina_url = format!("https://r.jina.ai/{url}");
    let res = client
        .get(&jina_url)
        .header("Accept", "text/markdown")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Jina Reader fallback failed with HTTP {}", res.status().as_u16()));
    }
    read_text_limited(res, MAX_DOCUMENT_BYTES).await
}

pub async fn fetch_clean_web(state: &AppState, args: &Value) -> ToolCallResult {
    fetch_clean_web_with(&SafeFetcher::public(), state, args).await
}

#[doc(hidden)]
pub async fn fetch_clean_web_with(
    fetcher: &SafeFetcher,
    state: &AppState,
    args: &Value,
) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    let Ok(parsed_url) = url::Url::parse(url) else {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL yang valid.");
    };
    let max_chars = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .unwrap_or(15000)
        .max(1) as usize;

    let cache_key = format!("web:{url}:{max_chars}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let mut extractor = "readability";
    let mut title = url.to_string();
    let mut markdown = String::new();

    match extract_with_readability(fetcher, url).await {
        Ok(Some((t, md))) => {
            title = t;
            markdown = md;
        }
        // A refused destination is never handed to the fallback reader.
        Err(e) if e.is_rejected_destination() => return ToolCallResult::error(e.to_string()),
        _ => {}
    }

    if markdown.is_empty() {
        extractor = "jina-reader";
        // Send the normalized form that was validated, not the raw input.
        match extract_with_jina_reader(&state.http, parsed_url.as_str()).await {
            Ok(md) => markdown = md,
            Err(e) => return ToolCallResult::error(e),
        }
    }

    let char_len = markdown.chars().count();
    let truncated = char_len > max_chars;
    let content = if truncated {
        let head: String = markdown.chars().take(max_chars).collect();
        format!("{head}\n\n...[truncated]")
    } else {
        markdown
    };

    let output = format!(
        "# {title}\nSource: {url}\nExtractor: {extractor}\nTruncated: {truncated}\n\n{content}"
    );
    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(600));

    ToolCallResult::text(output)
}

pub async fn check_news_history(state: &AppState, owner_id: &str, args: &Value) -> ToolCallResult {
    let days = args
        .get("days")
        .and_then(|v| v.as_i64())
        .unwrap_or(7)
        .clamp(1, 30);
    let keyword = args.get("keyword").and_then(|v| v.as_str());

    match state.db.query_news_history(owner_id, days, keyword).await {
        Ok(rows) => ToolCallResult::json_pretty(&serde_json::json!({
            "days": days,
            "keyword": keyword,
            "count": rows.len(),
            "items": rows,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}

pub fn parse_rss_or_atom(xml: &str, source_url: &str, limit: usize) -> Vec<FeedItem> {
    static RE_ITEM: OnceLock<Regex> = OnceLock::new();
    static RE_ENTRY: OnceLock<Regex> = OnceLock::new();
    static RE_TITLE: OnceLock<Regex> = OnceLock::new();
    static RE_LINK_TAG: OnceLock<Regex> = OnceLock::new();
    static RE_LINK_HREF: OnceLock<Regex> = OnceLock::new();
    static RE_PUB: OnceLock<Regex> = OnceLock::new();
    static RE_CDATA: OnceLock<Regex> = OnceLock::new();
    static RE_WS: OnceLock<Regex> = OnceLock::new();

    let re_item = RE_ITEM.get_or_init(|| Regex::new(r"(?s)<item(?:\s[^>]*)?>(.*?)</item>").unwrap());
    let re_entry =
        RE_ENTRY.get_or_init(|| Regex::new(r"(?s)<entry(?:\s[^>]*)?>(.*?)</entry>").unwrap());
    let re_title =
        RE_TITLE.get_or_init(|| Regex::new(r"(?s)<title(?:\s[^>]*)?>(.*?)</title>").unwrap());
    let re_link_tag =
        RE_LINK_TAG.get_or_init(|| Regex::new(r"(?s)<link(?:\s[^>]*)?>(.*?)</link>").unwrap());
    let re_link_href = RE_LINK_HREF
        .get_or_init(|| Regex::new(r#"(?i)<link[^>]*\bhref=["']([^"']+)["']"#).unwrap());
    let re_pub = RE_PUB.get_or_init(|| {
        Regex::new(r"(?s)<(?:pubDate|published|updated)(?:\s[^>]*)?>(.*?)</(?:pubDate|published|updated)>")
            .unwrap()
    });
    let re_cdata = RE_CDATA.get_or_init(|| Regex::new(r"(?s)<!\[CDATA\[(.*?)\]\]>").unwrap());
    let re_ws = RE_WS.get_or_init(|| Regex::new(r"\s+").unwrap());

    let clean_text = |raw: &str| -> String {
        let unwrapped = re_cdata.replace_all(raw.trim(), "$1");
        re_ws.replace_all(unwrapped.trim(), " ").into_owned()
    };

    let mut items = Vec::new();
    let is_rss = re_item.is_match(xml);
    let captures: Vec<&str> = if is_rss {
        re_item
            .captures_iter(xml)
            .filter_map(|c| c.get(1).map(|m| m.as_str()))
            .collect()
    } else {
        re_entry
            .captures_iter(xml)
            .filter_map(|c| c.get(1).map(|m| m.as_str()))
            .collect()
    };

    for block in captures.into_iter().take(limit) {
        let title = re_title
            .captures(block)
            .map(|c| clean_text(&c[1]))
            .unwrap_or_default();
        let link = re_link_href
            .captures(block)
            .map(|c| c[1].trim().to_string())
            .or_else(|| {
                re_link_tag
                    .captures(block)
                    .map(|c| clean_text(&c[1]))
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| source_url.to_string());
        let published_at = re_pub
            .captures(block)
            .map(|c| clean_text(&c[1]))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Utc::now().to_rfc3339());

        if !title.is_empty() {
            items.push(FeedItem {
                title,
                url: link,
                source: source_url.to_string(),
                published_at,
                score: None,
            });
        }
    }

    items
}

pub async fn fetch_rss_feed(state: &AppState, args: &Value) -> ToolCallResult {
    fetch_rss_feed_with(&SafeFetcher::public(), state, args).await
}

#[doc(hidden)]
pub async fn fetch_rss_feed_with(
    fetcher: &SafeFetcher,
    state: &AppState,
    args: &Value,
) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if url.is_empty() || url::Url::parse(url).is_err() {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL RSS/Atom yang valid.");
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, 30) as usize;

    let cache_key = format!("rss:{url}:{limit}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let mut request = FetchRequest::get(url).header(
        "accept",
        "application/rss+xml, application/atom+xml, application/xml, text/xml",
    );
    request.timeout = Duration::from_secs(12);
    request.max_body = MAX_DOCUMENT_BYTES;
    let res = match fetcher.fetch(request).await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal mengambil RSS feed: {e}")),
    };

    if !res.status.is_success() {
        return ToolCallResult::error(format!("RSS feed HTTP {}", res.status.as_u16()));
    }

    let xml = match res.into_text() {
        Ok(t) => t,
        Err(e) => return ToolCallResult::error(format!("Gagal membaca body RSS: {e}")),
    };

    let items = parse_rss_or_atom(&xml, url, limit);
    let payload = serde_json::to_string_pretty(&serde_json::json!({
        "feed_url": url,
        "count": items.len(),
        "items": items,
    }))
    .unwrap_or_else(|_| "{}".to_string());

    if !items.is_empty() {
        state
            .cache
            .set(cache_key, payload.clone(), Duration::from_secs(300));
    }

    ToolCallResult::text(payload)
}

/// "." and ".." survive percent-encoding and would rewrite a fixed-host path.
fn is_dot_segment(value: &str) -> bool {
    value == "." || value == ".."
}

fn is_github_name(value: &str) -> bool {
    !value.is_empty()
        && !is_dot_segment(value)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn parse_github_repo_slug(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim().trim_end_matches(".git").trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(u) = url::Url::parse(trimmed) {
        if u.host_str().is_some_and(|h| h.contains("github.com")) {
            let mut segs = u.path_segments()?;
            let owner = segs.next()?.trim();
            let repo = segs.next()?.trim();
            if is_github_name(owner) && is_github_name(repo) {
                return Some((owner.to_string(), repo.to_string()));
            }
        }
        return None;
    }
    let (owner, repo) = trimmed.split_once('/')?;
    let owner = owner.trim();
    let repo = repo.trim();
    if !is_github_name(owner) || !is_github_name(repo) {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

pub async fn fetch_github_repo_info(
    state: &AppState,
    user_id: Option<&str>,
    args: &Value,
) -> ToolCallResult {
    let raw_repo = args.get("repo").and_then(|v| v.as_str()).unwrap_or("");
    let Some((owner, repo)) = parse_github_repo_slug(raw_repo) else {
        return ToolCallResult::error(
            "Validasi gagal: repo harus berformat 'owner/repo' atau URL GitHub yang valid.",
        );
    };
    let include_readme = args
        .get("include_readme")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let github_token = if user_id.is_some() {
        get_user_vault_config(state.db.as_ref(), user_id, &state.env)
            .await
            .ok()
            .flatten()
            .and_then(|c| c.github_token)
            .filter(|t| !t.is_empty())
    } else {
        None
    };

    let cache_key = format!("gh:{owner}/{repo}:{include_readme}");
    if github_token.is_none() {
        if let Some(cached) = state.cache.get(&cache_key) {
            return ToolCallResult::text(cached);
        }
    }

    let repo_url = format!("https://api.github.com/repos/{owner}/{repo}");
    let mut req = state
        .http
        .get(&repo_url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "personal-mcp-hub/1.0")
        .timeout(Duration::from_secs(12));
    if let Some(ref tok) = github_token {
        req = req.header("Authorization", format!("Bearer {tok}"));
    }

    let res = match req.send().await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal menghubungi GitHub API: {e}")),
    };

    if res.status().as_u16() == 404 {
        return ToolCallResult::error(if github_token.is_none() {
            format!(
                "Repository '{owner}/{repo}' tidak ditemukan atau bersifat private. Jika repo private, login via /mcp/oauth dan simpan GitHub Personal Token di {}/dashboard.",
                state.env.public_base_url
            )
        } else {
            format!("Repository '{owner}/{repo}' tidak ditemukan atau token GitHub Anda tidak memiliki akses.")
        });
    }
    if res.status().as_u16() == 403 && github_token.is_none() {
        // Fallback ke raw.githubusercontent.com + halaman github.com jika API kena rate-limit 403
        let mut readme_fallback: Option<String> = None;
        if include_readme {
            for branch in ["main", "master"] {
                let raw_url = format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{branch}/README.md"
                );
                if let Ok(r) = state.http.get(&raw_url).timeout(Duration::from_secs(8)).send().await {
                    if r.status().is_success() {
                        if let Ok(txt) = r.text().await {
                            let clipped = if txt.chars().count() > 6000 {
                                let head: String = txt.chars().take(6000).collect();
                                format!("{head}\n\n...[truncated]")
                            } else {
                                txt
                            };
                            readme_fallback = Some(clipped);
                            break;
                        }
                    }
                }
            }
        }
        let html_url = format!("https://github.com/{owner}/{repo}");
        let mut description_fallback: Option<String> = None;
        if let Ok(r) = state.http.get(&html_url).timeout(Duration::from_secs(8)).send().await {
            if r.status().is_success() {
                if let Ok(html) = r.text().await {
                    let needle = r#"<meta name="description" content=""#;
                    if let Some((_, rest)) = html.split_once(needle) {
                        if let Some((desc, _)) = rest.split_once('"') {
                            description_fallback = Some(desc.to_string());
                        }
                    }
                }
            }
        }
        if readme_fallback.is_some() || description_fallback.is_some() {
            let output = serde_json::to_string_pretty(&serde_json::json!({
                "full_name": format!("{owner}/{repo}"),
                "private": false,
                "authenticated_request": false,
                "source": "github-raw-fallback (API rate-limited 403)",
                "html_url": html_url,
                "description": description_fallback,
                "readme": readme_fallback,
            }))
            .unwrap_or_else(|_| "{}".to_string());
            state
                .cache
                .set(cache_key, output.clone(), Duration::from_secs(600));
            return ToolCallResult::text(output);
        }
    }

    if !res.status().is_success() {
        return ToolCallResult::error(format!("GitHub API HTTP {}", res.status().as_u16()));
    }

    let meta: Value = match res.json().await {
        Ok(v) => v,
        Err(e) => return ToolCallResult::error(format!("Gagal parse GitHub metadata: {e}")),
    };

    // Latest release (best-effort)
    let rel_url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
    let mut rel_req = state
        .http
        .get(&rel_url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "personal-mcp-hub/1.0")
        .timeout(Duration::from_secs(8));
    if let Some(ref tok) = github_token {
        rel_req = rel_req.header("Authorization", format!("Bearer {tok}"));
    }
    let latest_release = match rel_req.send().await {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.ok().map(|v| {
            serde_json::json!({
                "tag_name": v.get("tag_name"),
                "name": v.get("name"),
                "published_at": v.get("published_at"),
                "html_url": v.get("html_url"),
            })
        }),
        _ => None,
    };

    // README (best-effort)
    let readme_snippet = if include_readme {
        let rm_url = format!("https://api.github.com/repos/{owner}/{repo}/readme");
        let mut rm_req = state
            .http
            .get(&rm_url)
            .header("Accept", "application/vnd.github.raw+json")
            .header("User-Agent", "personal-mcp-hub/1.0")
            .timeout(Duration::from_secs(10));
        if let Some(ref tok) = github_token {
            rm_req = rm_req.header("Authorization", format!("Bearer {tok}"));
        }
        match rm_req.send().await {
            Ok(r) if r.status().is_success() => r.text().await.ok().map(|txt| {
                if txt.chars().count() > 6000 {
                    let head: String = txt.chars().take(6000).collect();
                    format!("{head}\n\n...[truncated]")
                } else {
                    txt
                }
            }),
            _ => None,
        }
    } else {
        None
    };

    let is_private = meta.get("private").and_then(|v| v.as_bool()).unwrap_or(false);
    let output = serde_json::to_string_pretty(&serde_json::json!({
        "full_name": meta.get("full_name"),
        "private": is_private,
        "authenticated_request": github_token.is_some(),
        "description": meta.get("description"),
        "html_url": meta.get("html_url"),
        "language": meta.get("language"),
        "stars": meta.get("stargazers_count"),
        "forks": meta.get("forks_count"),
        "open_issues": meta.get("open_issues_count"),
        "default_branch": meta.get("default_branch"),
        "license": meta.get("license").and_then(|l| l.get("spdx_id")),
        "topics": meta.get("topics"),
        "updated_at": meta.get("pushed_at"),
        "latest_release": latest_release,
        "readme": readme_snippet,
    }))
    .unwrap_or_else(|_| "{}".to_string());

    // Never cache private repo responses in shared in-memory cache
    if github_token.is_none() && !is_private {
        state
            .cache
            .set(cache_key, output.clone(), Duration::from_secs(600));
    }

    ToolCallResult::text(output)
}

pub async fn check_package_registry(state: &AppState, args: &Value) -> ToolCallResult {
    let ecosystem = args
        .get("ecosystem")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let package = args
        .get("package")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    if package.is_empty() {
        return ToolCallResult::error("Validasi gagal: package wajib diisi.");
    }
    if is_dot_segment(package) {
        return ToolCallResult::error("Validasi gagal: nama package tidak valid.");
    }
    if !matches!(ecosystem.as_str(), "npm" | "crates" | "pypi") {
        return ToolCallResult::error(
            "Validasi gagal: ecosystem harus salah satu dari 'npm', 'crates', atau 'pypi'.",
        );
    }

    let cache_key = format!("pkg:{ecosystem}:{package}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let result_json = match ecosystem.as_str() {
        "npm" => {
            let url = format!("https://registry.npmjs.org/{}/latest", urlencoding::encode(package));
            let res = state.http.get(&url).timeout(Duration::from_secs(10)).send().await;
            match res {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or(Value::Null);
                    serde_json::json!({
                        "ecosystem": "npm",
                        "package": v.get("name").cloned().unwrap_or_else(|| json!(package)),
                        "latest_version": v.get("version"),
                        "description": v.get("description"),
                        "license": v.get("license"),
                        "homepage": v.get("homepage"),
                    })
                }
                Ok(r) => return ToolCallResult::error(format!("npm registry HTTP {}", r.status().as_u16())),
                Err(e) => return ToolCallResult::error(format!("Gagal query npm: {e}")),
            }
        }
        "crates" => {
            let url = format!("https://crates.io/api/v1/crates/{}", urlencoding::encode(package));
            let res = state
                .http
                .get(&url)
                .header("User-Agent", "personal-mcp-hub/1.0")
                .timeout(Duration::from_secs(10))
                .send()
                .await;
            match res {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or(Value::Null);
                    let c = v.get("crate").cloned().unwrap_or(Value::Null);
                    serde_json::json!({
                        "ecosystem": "crates",
                        "package": c.get("name").cloned().unwrap_or_else(|| json!(package)),
                        "latest_version": c.get("max_stable_version").or_else(|| c.get("max_version")),
                        "description": c.get("description"),
                        "downloads": c.get("downloads"),
                        "homepage": c.get("homepage").or_else(|| c.get("repository")),
                        "updated_at": c.get("updated_at"),
                    })
                }
                Ok(r) => return ToolCallResult::error(format!("crates.io HTTP {}", r.status().as_u16())),
                Err(e) => return ToolCallResult::error(format!("Gagal query crates.io: {e}")),
            }
        }
        _ => {
            let url = format!("https://pypi.org/pypi/{}/json", urlencoding::encode(package));
            let res = state.http.get(&url).timeout(Duration::from_secs(10)).send().await;
            match res {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or(Value::Null);
                    let info = v.get("info").cloned().unwrap_or(Value::Null);
                    serde_json::json!({
                        "ecosystem": "pypi",
                        "package": info.get("name").cloned().unwrap_or_else(|| json!(package)),
                        "latest_version": info.get("version"),
                        "description": info.get("summary"),
                        "license": info.get("license"),
                        "homepage": info.get("home_page").or_else(|| info.get("project_url")),
                        "requires_python": info.get("requires_python"),
                    })
                }
                Ok(r) => return ToolCallResult::error(format!("PyPI HTTP {}", r.status().as_u16())),
                Err(e) => return ToolCallResult::error(format!("Gagal query PyPI: {e}")),
            }
        }
    };

    let output = serde_json::to_string_pretty(&result_json).unwrap_or_else(|_| "{}".to_string());
    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(600));
    ToolCallResult::text(output)
}

pub async fn fetch_wikipedia_summary(state: &AppState, args: &Value) -> ToolCallResult {
    let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
    if title.is_empty() {
        return ToolCallResult::error("Validasi gagal: title wajib diisi.");
    }
    if is_dot_segment(title) {
        return ToolCallResult::error("Validasi gagal: title tidak valid.");
    }
    let lang = match args.get("lang").and_then(|v| v.as_str()).unwrap_or("en") {
        "id" => "id",
        _ => "en",
    };

    let cache_key = format!("wiki:{lang}:{}", title.to_lowercase());
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let slug = title.replace(' ', "_");
    let url = format!(
        "https://{lang}.wikipedia.org/api/rest_v1/page/summary/{}",
        urlencoding::encode(&slug)
    );
    let res = match state
        .http
        .get(&url)
        .header("User-Agent", "personal-mcp-hub/1.0")
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal menghubungi Wikipedia: {e}")),
    };

    if !res.status().is_success() {
        return ToolCallResult::error(format!("Wikipedia HTTP {}", res.status().as_u16()));
    }

    let v: Value = match res.json().await {
        Ok(j) => j,
        Err(e) => return ToolCallResult::error(format!("Gagal parse Wikipedia JSON: {e}")),
    };

    let output = serde_json::to_string_pretty(&serde_json::json!({
        "lang": lang,
        "title": v.get("title"),
        "description": v.get("description"),
        "extract": v.get("extract"),
        "url": v.get("content_urls").and_then(|c| c.get("desktop")).and_then(|d| d.get("page")),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(600));
    ToolCallResult::text(output)
}

pub async fn check_package_vulnerabilities(state: &AppState, args: &Value) -> ToolCallResult {
    let cve_id = args
        .get("cve_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let ecosystem = args
        .get("ecosystem")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let package = args
        .get("package")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let version = args
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(id) = cve_id {
        if is_dot_segment(id) {
            return ToolCallResult::error("Validasi gagal: cve_id tidak valid.");
        }
        let cache_key = format!("osv:id:{id}");
        if let Some(cached) = state.cache.get(&cache_key) {
            return ToolCallResult::text(cached);
        }
        let url = format!("https://api.osv.dev/v1/vulns/{}", urlencoding::encode(id));
        let res = match state.http.get(&url).timeout(Duration::from_secs(10)).send().await {
            Ok(r) => r,
            Err(e) => return ToolCallResult::error(format!("Gagal query OSV.dev: {e}")),
        };
        if !res.status().is_success() {
            return ToolCallResult::error(format!("OSV.dev HTTP {}", res.status().as_u16()));
        }
        let v: Value = res.json().await.unwrap_or(Value::Null);
        let output = serde_json::to_string_pretty(&json!({
            "id": v.get("id"),
            "summary": v.get("summary"),
            "details": v.get("details"),
            "severity": v.get("severity"),
            "published": v.get("published"),
            "modified": v.get("modified"),
            "references": v.get("references").and_then(|r| r.as_array()).map(|a| a.iter().take(5).cloned().collect::<Vec<_>>()),
        }))
        .unwrap_or_else(|_| "{}".to_string());
        state
            .cache
            .set(cache_key, output.clone(), Duration::from_secs(600));
        return ToolCallResult::text(output);
    }

    let (Some(eco), Some(pkg)) = (ecosystem, package) else {
        return ToolCallResult::error(
            "Validasi gagal: berikan 'cve_id' atau kombinasi 'ecosystem' + 'package'.",
        );
    };

    let osv_eco = match eco.to_lowercase().as_str() {
        "npm" => "npm",
        "pypi" => "PyPI",
        "crates" | "crates.io" | "cargo" => "crates.io",
        "go" | "golang" => "Go",
        "packagist" | "composer" => "Packagist",
        _ => eco,
    };

    let mut query_body = json!({
        "package": {
            "name": pkg,
            "ecosystem": osv_eco,
        }
    });
    if let Some(ver) = version {
        query_body["version"] = Value::String(ver.to_string());
    }

    let res = match state
        .http
        .post("https://api.osv.dev/v1/query")
        .json(&query_body)
        .timeout(Duration::from_secs(12))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal query OSV.dev: {e}")),
    };
    if !res.status().is_success() {
        return ToolCallResult::error(format!("OSV.dev HTTP {}", res.status().as_u16()));
    }
    let data: Value = res.json().await.unwrap_or(Value::Null);
    let vulns: Vec<Value> = data
        .get("vulns")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .take(15)
        .map(|v| {
            json!({
                "id": v.get("id"),
                "summary": v.get("summary"),
                "published": v.get("published"),
                "severity": v.get("severity"),
            })
        })
        .collect();

    ToolCallResult::json_pretty(&json!({
        "ecosystem": osv_eco,
        "package": pkg,
        "version": version,
        "vulnerability_count": vulns.len(),
        "vulnerabilities": vulns,
    }))
}
