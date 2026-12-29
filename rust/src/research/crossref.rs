//! Crossref DOI lookup, BibTeX, APA and `verify_doi`.

use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::time::Instant;

use super::{clip, plain_text, str_arg};
use crate::services::security::read_text_limited;
use crate::state::AppState;
use crate::tools::ToolCallResult;

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const MAX_CACHED: usize = 16 * 1024;
const QUEUE_WAIT: Duration = Duration::from_secs(10);
pub(crate) const UNAVAILABLE: &str = "Crossref tidak bisa dihubungi atau sedang sibuk. Status DOI belum diketahui, bukan berarti DOI salah. Coba lagi nanti.";

#[derive(Debug, Clone)]
pub(crate) struct Person {
    pub family: String,
    pub given: String,
    /// Organisations have a single name instead.
    pub name: String,
}

/// Parsed Crossref record. Empty means Crossref did not provide it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Work {
    pub doi: String,
    pub kind: String,
    pub title: String,
    pub authors: Vec<Person>,
    pub editors: Vec<Person>,
    pub container: String,
    pub publisher: String,
    pub institution: String,
    pub conference: String,
    /// Year, month, day as far as known.
    pub date: Vec<u32>,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub article_number: String,
    pub issn: String,
    pub isbn: String,
    pub language: String,
    pub abstract_text: String,
    /// Editorial updates published about this work.
    pub updated_by: Vec<Value>,
    /// Set when this record is itself a notice about another work.
    pub updates: Vec<Value>,
}

impl Work {
    pub fn year(&self) -> Option<u32> {
        self.date.first().copied()
    }

    pub fn iso_date(&self) -> String {
        self.date
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if i == 0 {
                    n.to_string()
                } else {
                    format!("{n:02}")
                }
            })
            .collect::<Vec<_>>()
            .join("-")
    }

    pub fn retracted(&self) -> bool {
        self.updated_by.iter().any(|u| {
            matches!(
                u["type"].as_str(),
                Some("retraction" | "withdrawal" | "removal" | "partial_retraction")
            )
        })
    }

    pub fn warning(&self) -> Option<&'static str> {
        if self.retracted() {
            Some("PERHATIAN: Crossref mencatat RETRAKSI atau penarikan untuk karya ini.")
        } else if self
            .updated_by
            .iter()
            .any(|u| u["type"] == "expression_of_concern")
        {
            Some("PERHATIAN: ada pernyataan keprihatinan (expression of concern) untuk karya ini.")
        } else {
            None
        }
    }
}

pub(crate) enum Lookup {
    Found(Box<Work>),
    NotFound,
    Unavailable,
}

/// Lowercase DOI without URL or `doi:` prefix, or `None` when it is not a DOI.
pub(crate) fn normalize_doi(raw: &str) -> Option<String> {
    let mut doi = raw.trim().to_ascii_lowercase();
    for prefix in [
        "https://",
        "http://",
        "dx.doi.org/",
        "doi.org/",
        "doi:",
        " ",
    ] {
        if let Some(rest) = doi.strip_prefix(prefix) {
            doi = rest.trim_start().to_string();
        }
    }
    let (prefix, suffix) = doi.split_once('/')?;
    let registrant = prefix.strip_prefix("10.")?;
    let valid = doi.len() <= 256
        && registrant.len() >= 4
        && registrant.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !suffix.is_empty()
        && !doi.chars().any(|c| c.is_whitespace() || c.is_control());
    valid.then_some(doi)
}

/// `doi` must come from [`normalize_doi`].
pub(crate) async fn lookup(state: &AppState, doi: &str) -> Lookup {
    let cache_key = format!("crossref:{doi}");
    if let Some(body) = state.cache.get(&cache_key) {
        return parse(&body);
    }
    let research = &state.research;
    let Ok(mut url) = url::Url::parse(&format!(
        "{}/works/{}",
        research.crossref_base,
        urlencoding::encode(doi)
    )) else {
        return Lookup::Unavailable;
    };
    let mailto = state.env.crossref_mailto.trim();
    if !mailto.is_empty() {
        url.query_pairs_mut().append_pair("mailto", mailto);
    }

    let Ok(Ok(_slot)) = tokio::time::timeout(QUEUE_WAIT, research.crossref_slots.acquire()).await
    else {
        return Lookup::Unavailable;
    };
    {
        let mut next = research.crossref_next.lock().await;
        // A long pause (Retry-After) is answered now rather than slept through.
        if *next > Instant::now() + QUEUE_WAIT {
            return Lookup::Unavailable;
        }
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + research.crossref_interval;
    }

    let Ok(response) = research.http.get(url).send().await else {
        return Lookup::Unavailable;
    };
    match response.status().as_u16() {
        200 => {}
        404 => return Lookup::NotFound,
        429 => {
            let wait = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(5)
                .min(600);
            *research.crossref_next.lock().await = Instant::now() + Duration::from_secs(wait);
            return Lookup::Unavailable;
        }
        _ => return Lookup::Unavailable,
    }
    let Ok(body) = read_text_limited(response, MAX_RESPONSE).await else {
        return Lookup::Unavailable;
    };
    let result = parse(&body);
    // Large records (long reference lists) are not worth 128 cache slots.
    if matches!(result, Lookup::Found(_)) && body.len() <= MAX_CACHED {
        state.cache.set(cache_key, body, Duration::from_secs(600));
    }
    result
}

fn parse(body: &str) -> Lookup {
    let Ok(data) = serde_json::from_str::<Value>(body) else {
        return Lookup::Unavailable;
    };
    let m = &data["message"];
    let Some(doi) = m["DOI"].as_str() else {
        return Lookup::Unavailable;
    };
    // Crossref wraps many strings in a one element array.
    let first = |v: &Value| {
        let s = v.as_str().or_else(|| v[0].as_str()).unwrap_or("");
        clip(&plain_text(s), 500)
    };
    let people = |v: &Value| {
        let field = |p: &Value, k: &str| clip(p[k].as_str().unwrap_or("").trim(), 200);
        v.as_array()
            .into_iter()
            .flatten()
            .take(100)
            .map(|p| Person {
                family: field(p, "family"),
                given: field(p, "given"),
                name: field(p, "name"),
            })
            .filter(|p| !p.family.is_empty() || !p.name.is_empty())
            .collect()
    };
    let date = ["published", "issued", "published-print", "published-online"]
        .iter()
        .find_map(|k| {
            let parts: Vec<u32> = m[*k]["date-parts"][0]
                .as_array()?
                .iter()
                .take(3)
                .map_while(|n| n.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect();
            (!parts.is_empty()).then_some(parts)
        })
        .unwrap_or_default();
    let notices = |v: &Value| {
        v.as_array()
            .into_iter()
            .flatten()
            .take(20)
            .map(|u| {
                let mut out = Map::new();
                for (to, from) in [("type", "type"), ("doi", "DOI"), ("source", "source")] {
                    if let Some(s) = u[from].as_str() {
                        out.insert(to.into(), clip(s, 200).into());
                    }
                }
                if let Some(parts) = u["updated"]["date-parts"][0].as_array() {
                    let text: Vec<String> = parts
                        .iter()
                        .take(3)
                        .filter_map(Value::as_u64)
                        .map(|n| format!("{n:02}"))
                        .collect();
                    out.insert("date".into(), text.join("-").into());
                }
                Value::from(out)
            })
            .collect()
    };
    Lookup::Found(Box::new(Work {
        doi: clip(&doi.to_ascii_lowercase(), 256),
        kind: first(&m["type"]),
        title: first(&m["title"]),
        authors: people(&m["author"]),
        editors: people(&m["editor"]),
        container: first(&m["container-title"]),
        publisher: first(&m["publisher"]),
        institution: first(&m["institution"][0]["name"]),
        conference: first(&m["event"]["name"]),
        date,
        volume: first(&m["volume"]),
        issue: first(&m["issue"]),
        pages: first(&m["page"]),
        article_number: first(&m["article-number"]),
        issn: first(&m["ISSN"]),
        isbn: first(&m["ISBN"]),
        language: first(&m["language"]),
        abstract_text: clip(&plain_text(m["abstract"].as_str().unwrap_or("")), 3000),
        updated_by: notices(&m["updated-by"]),
        updates: notices(&m["update-to"]),
    }))
}

fn latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str(r"\textbackslash{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '{' | '}' | '%' | '&' | '#' | '_' | '$' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn bibtex(work: &Work) -> String {
    let (entry, container_field, publisher_field) = match work.kind.as_str() {
        "journal-article" => ("article", "journal", "publisher"),
        "proceedings-article" => ("inproceedings", "booktitle", "publisher"),
        "book" | "monograph" | "edited-book" | "reference-book" => ("book", "series", "publisher"),
        "book-chapter" | "book-section" | "book-part" | "reference-entry" => {
            ("incollection", "booktitle", "publisher")
        }
        "report" => ("techreport", "series", "institution"),
        _ => ("misc", "howpublished", "publisher"),
    };
    let surname = work
        .authors
        .first()
        .map(|a| {
            if a.family.is_empty() {
                &a.name
            } else {
                &a.family
            }
        })
        .map(|s| {
            s.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ref".into());
    let key = format!(
        "{surname}{}",
        work.year().map(|y| y.to_string()).unwrap_or_default()
    );
    let names = |people: &[Person]| {
        people
            .iter()
            .map(|p| {
                if p.family.is_empty() {
                    format!("{{{}}}", latex(&p.name))
                } else if p.given.is_empty() {
                    latex(&p.family)
                } else {
                    format!("{}, {}", latex(&p.family), latex(&p.given))
                }
            })
            .collect::<Vec<_>>()
            .join(" and ")
    };
    let pages = if work.pages.is_empty() {
        latex(&work.article_number)
    } else {
        latex(&work.pages).replace('-', "--").replace("----", "--")
    };
    let fields = [
        ("author", names(&work.authors)),
        ("editor", names(&work.editors)),
        ("title", latex(&work.title)),
        (container_field, latex(&work.container)),
        (
            "year",
            work.year().map(|y| y.to_string()).unwrap_or_default(),
        ),
        ("volume", latex(&work.volume)),
        ("number", latex(&work.issue)),
        ("pages", pages),
        (publisher_field, latex(&work.publisher)),
        ("doi", work.doi.replace(['{', '}'], "")),
    ];
    let body: Vec<String> = fields
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("  {k} = {{{v}}}"))
        .collect();
    format!("@{entry}{{{key},\n{}\n}}", body.join(",\n"))
}

/// APA 7 style reference. Title capitalisation is kept as Crossref has it.
pub(crate) fn apa(work: &Work) -> String {
    let name = |p: &Person| {
        if p.family.is_empty() {
            return p.name.clone();
        }
        let initials: Vec<String> = p
            .given
            .split_whitespace()
            .filter_map(|part| {
                let letters: Vec<String> = part
                    .split('-')
                    .filter_map(|s| s.chars().next())
                    .map(|c| format!("{c}."))
                    .collect();
                (!letters.is_empty()).then(|| letters.join("-"))
            })
            .collect();
        if initials.is_empty() {
            p.family.clone()
        } else {
            format!("{}, {}", p.family, initials.join(" "))
        }
    };
    let dot = |s: String| {
        if s.ends_with(['.', '?', '!']) {
            s
        } else {
            format!("{s}.")
        }
    };
    let all: Vec<String> = work.authors.iter().map(name).collect();
    let authors = match all.len() {
        0 => String::new(),
        1 => all[0].clone(),
        n if n <= 20 => format!("{}, & {}", all[..n - 1].join(", "), all[n - 1]),
        n => format!("{}, . . . {}", all[..19].join(", "), all[n - 1]),
    };
    let year = work
        .year()
        .map(|y| format!("({y})."))
        .unwrap_or_else(|| "(n.d.).".into());
    let title = (!work.title.is_empty()).then(|| dot(work.title.clone()));

    let mut parts = Vec::new();
    if authors.is_empty() {
        parts.extend(title);
        parts.push(year);
    } else {
        parts.push(dot(authors));
        parts.push(year);
        parts.extend(title);
    }
    let mut source = work.container.clone();
    if !source.is_empty() {
        if !work.volume.is_empty() {
            source.push_str(&format!(", {}", work.volume));
            if !work.issue.is_empty() {
                source.push_str(&format!("({})", work.issue));
            }
        }
        if !work.pages.is_empty() {
            source.push_str(&format!(", {}", work.pages));
        } else if !work.article_number.is_empty() {
            source.push_str(&format!(", Article {}", work.article_number));
        }
        parts.push(dot(source));
    }
    if work.kind != "journal-article" && !work.publisher.is_empty() {
        parts.push(dot(work.publisher.clone()));
    }
    parts.push(format!("https://doi.org/{}", work.doi));
    parts.join(" ")
}

fn metadata(work: &Work) -> Value {
    let names = |people: &[Person]| -> Vec<String> {
        people
            .iter()
            .take(30)
            .map(|p| {
                if p.family.is_empty() {
                    p.name.clone()
                } else {
                    format!("{} {}", p.given, p.family).trim().to_string()
                }
            })
            .collect()
    };
    let mut out = Map::new();
    for (key, value) in [
        ("doi", work.doi.clone()),
        ("type", work.kind.clone()),
        ("title", work.title.clone()),
        ("container_title", work.container.clone()),
        ("publisher", work.publisher.clone()),
        ("date", work.iso_date()),
        ("volume", work.volume.clone()),
        ("issue", work.issue.clone()),
        ("pages", work.pages.clone()),
        ("article_number", work.article_number.clone()),
        ("issn", work.issn.clone()),
        ("isbn", work.isbn.clone()),
        ("language", work.language.clone()),
        ("abstract", clip(&work.abstract_text, 1500)),
    ] {
        if !value.is_empty() {
            out.insert(key.into(), value.into());
        }
    }
    for (key, list) in [("authors", &work.authors), ("editors", &work.editors)] {
        if !list.is_empty() {
            out.insert(key.into(), names(list).into());
            if list.len() > 30 {
                out.insert(format!("{key}_total"), list.len().into());
            }
        }
    }
    out.into()
}

pub(crate) async fn verify_doi(state: &AppState, args: &Value) -> Result<ToolCallResult, String> {
    let doi = str_arg(args, "doi")
        .and_then(normalize_doi)
        .ok_or("Validasi gagal: doi harus berbentuk 10.xxxx/akhiran.")?;
    let result = match lookup(state, &doi).await {
        Lookup::Unavailable => return Err(UNAVAILABLE.into()),
        Lookup::NotFound => json!({
            "status": "not_found",
            "doi": doi,
            "message": "DOI ini tidak terdaftar di Crossref. Periksa penulisannya. DOI dari lembaga lain seperti DataCite (arXiv, Zenodo) juga tidak ada di Crossref.",
        }),
        Lookup::Found(work) => {
            let mut out = json!({
                "status": "found",
                "doi": work.doi,
                "metadata": metadata(&work),
                "bibtex": bibtex(&work),
                "apa": apa(&work),
                "retraction": {
                    "retracted": work.retracted(),
                    "notices": work.updated_by,
                    "note": "Berdasarkan data Crossref. Tidak adanya catatan bukan jaminan karya tidak bermasalah.",
                },
            });
            if let Some(warning) = work.warning() {
                out["warning"] = warning.into();
            }
            if !work.updates.is_empty() {
                out["this_record_updates"] = work.updates.clone().into();
            }
            out
        }
    };
    Ok(ToolCallResult::json_pretty(&result))
}
