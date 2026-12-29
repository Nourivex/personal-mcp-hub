//! Research tools: paper search, DOI verification, SEO audit and Zotero.

pub mod catalog;
pub mod crossref;
pub mod dashboard;
pub mod definitions;
pub mod openalex;
pub mod seo;
pub mod zotero;
pub mod zotero_tools;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::config::EnvConfig;
use crate::principal::Principal;
use crate::services::security::SafeFetcher;
use crate::state::AppState;
use crate::tools::ToolCallResult;

/// Outbound clients and limits. Base URLs are fixed here and never read from
/// env, so only test code holding the state exclusively can change them.
pub struct ResearchClients {
    pub openalex_base: String,
    pub crossref_base: String,
    pub zotero_base: String,
    pub fetcher: SafeFetcher,
    pub(crate) http: reqwest::Client,
    /// Never follows redirects: a custom key header would travel with them.
    pub(crate) zotero_http: reqwest::Client,
    pub(crate) crossref_slots: Semaphore,
    pub(crate) crossref_next: tokio::sync::Mutex<Instant>,
    pub(crate) crossref_interval: Duration,
    pub(crate) zotero_slots: Semaphore,
    /// Zotero `Backoff` and `Retry-After` deadlines; key 0 is hub-wide.
    pub(crate) zotero_pauses: Mutex<HashMap<u64, Instant>>,
    /// HTML parsing is the memory-heavy step on a 512 MB host.
    pub(crate) audit_slots: Semaphore,
}

impl ResearchClients {
    pub fn new(env: &EnvConfig) -> Self {
        let client = |redirect| {
            reqwest::Client::builder()
                .user_agent("PersonalMcpHub/1.0")
                .timeout(Duration::from_secs(15))
                .no_proxy()
                .redirect(redirect)
                .build()
                .expect("static HTTP client configuration")
        };
        // Crossref public pool: 5 req/s, concurrency 1. Polite pool: 10 and 3.
        let (interval, concurrency) = if env.crossref_mailto.is_empty() {
            (Duration::from_millis(200), 1)
        } else {
            (Duration::from_millis(100), 3)
        };
        Self {
            openalex_base: "https://api.openalex.org".into(),
            crossref_base: "https://api.crossref.org".into(),
            zotero_base: "https://api.zotero.org".into(),
            fetcher: SafeFetcher::public(),
            http: client(reqwest::redirect::Policy::limited(5)),
            zotero_http: client(reqwest::redirect::Policy::none()),
            crossref_slots: Semaphore::new(concurrency),
            crossref_next: tokio::sync::Mutex::new(Instant::now()),
            crossref_interval: interval,
            zotero_slots: Semaphore::new(4),
            zotero_pauses: Mutex::default(),
            audit_slots: Semaphore::new(2),
        }
    }
}

pub fn is_tool(name: &str) -> bool {
    catalog::ALL.iter().any(|t| t.name == name)
}

/// Access was already checked by the caller against `tool_rule`.
pub async fn call(
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> ToolCallResult {
    let result = match name {
        "search_papers" => openalex::search_papers(state, args).await,
        "verify_doi" => crossref::verify_doi(state, args).await,
        "audit_seo_page" => seo::audit_seo_page(state, args).await,
        _ => zotero_tools::call(state, principal, name, args).await,
    };
    result.unwrap_or_else(ToolCallResult::error)
}

/// A trimmed, non-empty string argument.
pub(crate) fn str_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// At most `max` characters, marked when something was cut.
pub(crate) fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_string(),
    }
}

/// Markup removed and whitespace collapsed.
pub(crate) fn plain_text(markup: &str) -> String {
    if !markup.contains(['<', '&']) {
        return collapse(markup);
    }
    // Tags from upstream metadata (JATS, note HTML); block ends become spaces.
    // The cut bounds parser time, which grows with the square of nesting depth.
    let markup = clip(markup, 20_000);
    let spaced = markup.replace("</p>", " </p>").replace("<br", " <br");
    collapse(&dom_query::Document::fragment(spaced).text())
}

pub(crate) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
