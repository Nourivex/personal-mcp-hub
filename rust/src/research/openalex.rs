//! `search_papers` over OpenAlex.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{clip, plain_text, str_arg};
use crate::services::security::read_text_limited;
use crate::state::AppState;
use crate::tools::ToolCallResult;

const SELECT: &str = "id,doi,display_name,publication_year,type,cited_by_count,is_retracted,authorships,primary_location,open_access,abstract_inverted_index";
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
/// Longest abstract rebuilt from the inverted index, in words.
const MAX_WORDS: usize = 400;

pub(crate) async fn search_papers(
    state: &AppState,
    args: &Value,
) -> Result<ToolCallResult, String> {
    let query = str_arg(args, "query").ok_or("Validasi gagal: query wajib diisi.")?;
    if query.chars().count() > 300 {
        return Err("Validasi gagal: query maksimal 300 karakter.".into());
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 25)
        .to_string();
    let year = |name| {
        args.get(name)
            .and_then(Value::as_u64)
            .filter(|y| (1000..=2999).contains(y))
    };
    let mut filters = Vec::new();
    match (year("year_from"), year("year_to")) {
        (None, None) => {}
        (from, to) => {
            let text = |y: Option<u64>| y.map(|y| y.to_string()).unwrap_or_default();
            filters.push(format!("publication_year:{}-{}", text(from), text(to)));
        }
    }
    if args.get("open_access_only").and_then(Value::as_bool) == Some(true) {
        filters.push("is_oa:true".to_string());
    }

    let mut url = url::Url::parse(&format!("{}/works", state.research.openalex_base))
        .map_err(|_| "Konfigurasi OpenAlex tidak valid.")?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("search", query)
            .append_pair("per_page", &limit)
            .append_pair("select", SELECT);
        if !filters.is_empty() {
            q.append_pair("filter", &filters.join(","));
        }
        match str_arg(args, "sort") {
            Some("cited") => q.append_pair("sort", "cited_by_count:desc"),
            Some("newest") => q.append_pair("sort", "publication_date:desc"),
            _ => &mut q,
        };
    }

    let cache_key = format!("openalex:{}", url.query().unwrap_or(""));
    if let Some(hit) = state.cache.get(&cache_key) {
        return Ok(ToolCallResult::text(hit));
    }

    let unavailable = "OpenAlex tidak bisa dihubungi saat ini. Coba lagi nanti.";
    let mut request = state.research.http.get(url);
    let key = state.env.openalex_api_key.trim();
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request.send().await.map_err(|_| unavailable)?;
    match response.status().as_u16() {
        200 => {}
        429 => {
            return Err("Kuota harian OpenAlex habis. Coba lagi besok, atau pemilik hub dapat mengisi OPENALEX_API_KEY.".into());
        }
        status => return Err(format!("{unavailable} (HTTP {status})")),
    }
    let body = read_text_limited(response, MAX_RESPONSE).await?;
    let data: Value = serde_json::from_str(&body).map_err(|_| unavailable)?;
    let results: Vec<Value> = data["results"]
        .as_array()
        .ok_or(unavailable)?
        .iter()
        .take(25)
        .map(paper)
        .collect();

    let text = serde_json::to_string_pretty(&json!({
        "total": data["meta"]["count"],
        "count": results.len(),
        "results": results,
        "source": "OpenAlex",
    }))
    .unwrap_or_default();
    state
        .cache
        .set(cache_key, text.clone(), Duration::from_secs(600));
    Ok(ToolCallResult::text(text))
}

/// Only what OpenAlex actually returned; absent fields are left out.
fn paper(work: &Value) -> Value {
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        if !value.is_null() {
            out.insert(key.to_string(), value);
        }
    };
    let text = |v: &Value, max| v.as_str().map(|s| clip(s, max)).map(Value::from);
    put(
        "title",
        work["display_name"]
            .as_str()
            .map(|t| clip(&plain_text(t), 300).into())
            .unwrap_or_default(),
    );
    put("doi", text(&work["doi"], 200).unwrap_or_default());
    put("openalex_id", text(&work["id"], 100).unwrap_or_default());
    put("year", work["publication_year"].clone());
    put("type", text(&work["type"], 40).unwrap_or_default());
    put("cited_by_count", work["cited_by_count"].clone());
    put("retracted", work["is_retracted"].clone());
    let authors: Vec<String> = work["authorships"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["author"]["display_name"].as_str())
        .take(10)
        .map(|n| clip(n, 100))
        .collect();
    if !authors.is_empty() {
        put("authors", authors.into());
    }
    put(
        "venue",
        text(&work["primary_location"]["source"]["display_name"], 200).unwrap_or_default(),
    );
    put("is_open_access", work["open_access"]["is_oa"].clone());
    put(
        "open_access_url",
        text(&work["open_access"]["oa_url"], 500).unwrap_or_default(),
    );
    if let Some(index) = work["abstract_inverted_index"].as_object() {
        let mut words: Vec<(u64, &str)> = index
            .iter()
            .flat_map(|(word, at)| {
                at.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .filter(|p| *p < MAX_WORDS as u64)
                    .map(move |p| (p, word.as_str()))
            })
            .take(MAX_WORDS)
            .collect();
        words.sort_unstable();
        let joined = words.iter().map(|w| w.1).collect::<Vec<_>>().join(" ");
        if !joined.is_empty() {
            put("abstract", clip(&joined, 700).into());
        }
    }
    out.into()
}
