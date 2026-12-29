//! The six Zotero tools.

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::crossref::{self, Lookup, Person, Work, normalize_doi};
use super::zotero::{self, ZoteroError, ZoteroLink, valid_object_key};
use super::{clip, plain_text, str_arg};
use crate::principal::Principal;
use crate::services::vault::load_vault;
use crate::state::AppState;
use crate::tools::ToolCallResult;

const MAX_OUTPUT: usize = 60_000;

type ToolResult = Result<ToolCallResult, String>;

fn zot(error: ZoteroError) -> String {
    error.message()
}

fn optional_key(args: &Value, name: &str) -> Result<Option<String>, String> {
    match str_arg(args, name) {
        None => Ok(None),
        Some(key) if valid_object_key(key) => Ok(Some(key.to_string())),
        Some(_) => Err(format!(
            "Validasi gagal: {name} harus kunci Zotero 8 karakter (huruf besar dan angka)."
        )),
    }
}

fn required_key(args: &Value, name: &str) -> Result<String, String> {
    optional_key(args, name)?.ok_or_else(|| format!("Validasi gagal: {name} wajib diisi."))
}

fn number(args: &Value, name: &str, default: u64, min: u64, max: u64) -> u64 {
    args.get(name)
        .and_then(Value::as_u64)
        .unwrap_or(default)
        .clamp(min, max)
}

pub(crate) async fn call(
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> ToolResult {
    let link = load_vault(state.db.as_ref(), principal, &state.env)
        .await?
        .and_then(|c| c.zotero)
        .ok_or("Zotero belum terhubung. Hubungkan di /dashboard.")?;
    match name {
        "search_zotero" => search(state, &link, args).await,
        "list_zotero_collections" => collections(state, &link, args).await,
        "get_zotero_item" => item(state, &link, args).await,
        "export_zotero_bibliography" => export(state, &link, args).await,
        "add_zotero_by_doi" if link.can_write => add_by_doi(state, &link, args).await,
        "add_zotero_note" if link.can_write => add_note(state, &link, args).await,
        _ => Err("API key Zotero Anda tidak punya izin tulis.".into()),
    }
}

fn creator_names(data: &Value, max: usize) -> Vec<String> {
    data["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .take(max)
        .map(|c| {
            let part = |k: &str| c[k].as_str().unwrap_or("");
            let full = format!(
                "{} {} {}",
                part("firstName"),
                part("lastName"),
                part("name")
            );
            clip(full.trim(), 100)
        })
        .filter(|n| !n.is_empty())
        .collect()
}

fn summary(entry: &Value) -> Value {
    let data = &entry["data"];
    let mut out = Map::new();
    out.insert("key".into(), entry["key"].clone());
    for (to, from) in [
        ("type", "itemType"),
        ("title", "title"),
        ("date", "date"),
        ("publication", "publicationTitle"),
        ("doi", "DOI"),
    ] {
        if let Some(s) = data[from].as_str().filter(|s| !s.is_empty()) {
            out.insert(to.into(), clip(s, 300).into());
        }
    }
    let creators = creator_names(data, 5);
    if !creators.is_empty() {
        out.insert("creators".into(), creators.into());
    }
    let tags: Vec<String> = data["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["tag"].as_str())
        .take(10)
        .map(|t| clip(t, 60))
        .collect();
    if !tags.is_empty() {
        out.insert("tags".into(), tags.into());
    }
    if entry["meta"]["numChildren"].is_u64() {
        out.insert("children".into(), entry["meta"]["numChildren"].clone());
    }
    out.into()
}

async fn search(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let collection = optional_key(args, "collection_key")?;
    let item_type = str_arg(args, "item_type");
    if item_type.is_some_and(|t| t.len() > 40 || !t.bytes().all(|b| b.is_ascii_alphabetic())) {
        return Err("Validasi gagal: item_type tidak valid, contoh: journalArticle, book.".into());
    }
    let start = number(args, "start", 0, 0, 100_000);
    let mut query = vec![
        ("limit", number(args, "limit", 20, 1, 50).to_string()),
        ("start", start.to_string()),
    ];
    if let Some(q) = str_arg(args, "query") {
        query.push(("q", clip(q, 300)));
        let full_text = args.get("full_text").and_then(Value::as_bool) == Some(true);
        let mode = if full_text {
            "everything"
        } else {
            "titleCreatorYear"
        };
        query.push(("qmode", mode.to_string()));
    }
    if let Some(t) = item_type {
        query.push(("itemType", t.to_string()));
    }
    if let Some(tag) = str_arg(args, "tag") {
        query.push(("tag", clip(tag, 100)));
    }
    // Child items only exist outside the `top` listing.
    let scope = if matches!(item_type, Some("note" | "attachment" | "annotation")) {
        "items"
    } else {
        "items/top"
    };
    let path = match &collection {
        Some(key) => format!("/collections/{key}/{scope}"),
        None => format!("/{scope}"),
    };
    let reply = zotero::get(state, link, &path, &query).await.map_err(zot)?;
    let items: Vec<Value> = reply
        .json()
        .map_err(zot)?
        .as_array()
        .into_iter()
        .flatten()
        .take(50)
        .map(summary)
        .collect();
    Ok(ToolCallResult::json_pretty(&json!({
        "total": reply.total,
        "start": start,
        "count": items.len(),
        "items": items,
    })))
}

async fn collections(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let parent = optional_key(args, "parent_key")?;
    let start = number(args, "start", 0, 0, 100_000);
    let path = match &parent {
        Some(key) => format!("/collections/{key}/collections"),
        None => "/collections".into(),
    };
    let query = [("limit", "100".to_string()), ("start", start.to_string())];
    let reply = zotero::get(state, link, &path, &query).await.map_err(zot)?;
    let list: Vec<Value> = reply
        .json()
        .map_err(zot)?
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .map(|c| {
            json!({
                "key": c["key"],
                "name": clip(c["data"]["name"].as_str().unwrap_or(""), 200),
                // Zotero uses `false` for top level collections.
                "parent_key": c["data"]["parentCollection"].as_str(),
                "items": c["meta"]["numItems"],
                "subcollections": c["meta"]["numCollections"],
            })
        })
        .collect();
    Ok(ToolCallResult::json_pretty(&json!({
        "total": reply.total,
        "start": start,
        "count": list.len(),
        "collections": list,
    })))
}

async fn item(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let key = required_key(args, "item_key")?;
    let entry = zotero::get(state, link, &format!("/items/{key}"), &[])
        .await
        .and_then(|r| r.json())
        .map_err(zot)?;

    let mut metadata = Map::new();
    if let Some(data) = entry["data"].as_object() {
        for (name, value) in data {
            if matches!(name.as_str(), "creators" | "tags" | "relations") {
                continue;
            }
            match value {
                Value::String(s) if !s.is_empty() => {
                    let text = if name == "note" {
                        plain_text(s)
                    } else {
                        s.clone()
                    };
                    metadata.insert(name.clone(), clip(&text, 3000).into());
                }
                Value::Array(a) if !a.is_empty() && a.len() <= 50 => {
                    metadata.insert(name.clone(), value.clone());
                }
                _ => {}
            }
        }
    }

    let mut out = summary(&entry);
    out["metadata"] = metadata.into();
    out["creators"] = creator_names(&entry["data"], 50).into();

    // Notes and attachments cannot have children of their own.
    let kind = entry["data"]["itemType"].as_str().unwrap_or("");
    if !matches!(kind, "note" | "attachment" | "annotation") {
        let children = zotero::get(
            state,
            link,
            &format!("/items/{key}/children"),
            &[("limit", "50".to_string())],
        )
        .await
        .and_then(|r| r.json())
        .map_err(zot)?;
        let (mut notes, mut attachments) = (Vec::new(), Vec::new());
        for child in children.as_array().into_iter().flatten().take(50) {
            let data = &child["data"];
            match data["itemType"].as_str() {
                Some("note") => notes.push(json!({
                    "key": child["key"],
                    "text": clip(&plain_text(data["note"].as_str().unwrap_or("")), 2000),
                })),
                Some("attachment") => attachments.push(json!({
                    "key": child["key"],
                    "title": data["title"].as_str().map(|s| clip(s, 200)),
                    "content_type": data["contentType"].as_str().map(|s| clip(s, 100)),
                    "filename": data["filename"].as_str().map(|s| clip(s, 200)),
                })),
                _ => {}
            }
        }
        out["notes"] = notes.into();
        out["attachments"] = attachments.into();
    }
    bounded(serde_json::to_string_pretty(&out).unwrap_or_default())
}

fn bounded(text: String) -> ToolResult {
    let clipped = clip(&text, MAX_OUTPUT);
    Ok(ToolCallResult::text(if clipped.len() < text.len() {
        format!("{clipped}\n[dipotong, persempit permintaan]")
    } else {
        clipped
    }))
}

fn valid_style(style: &str) -> bool {
    !style.is_empty()
        && style.len() <= 80
        && style
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn export(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let format = str_arg(args, "format").unwrap_or("bibliography");
    if !["bibliography", "bibtex", "ris", "csljson"].contains(&format) {
        return Err("Validasi gagal: format harus bibliography, bibtex, ris, atau csljson.".into());
    }
    let style = str_arg(args, "style").unwrap_or("apa");
    if !valid_style(style) {
        return Err("Validasi gagal: style harus nama gaya CSL, contoh: apa, ieee.".into());
    }
    let collection = optional_key(args, "collection_key")?;
    let keys: Vec<&str> = match args.get("item_keys") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) if list.len() <= 50 => list
            .iter()
            .map(|k| k.as_str().filter(|k| valid_object_key(k)))
            .collect::<Option<_>>()
            .ok_or("Validasi gagal: item_keys berisi kunci yang tidak valid.")?,
        Some(_) => return Err("Validasi gagal: item_keys maksimal 50 kunci.".into()),
    };

    let mut query = Vec::new();
    if format == "bibliography" {
        query.push(("format", "bib".to_string()));
        query.push(("style", style.to_string()));
    } else {
        query.push(("format", format.to_string()));
        query.push(("limit", number(args, "limit", 50, 1, 100).to_string()));
        query.push(("start", number(args, "start", 0, 0, 100_000).to_string()));
    }
    let scope = if keys.is_empty() {
        "items/top"
    } else {
        query.push(("itemKey", keys.join(",")));
        "items"
    };
    let path = match &collection {
        Some(key) => format!("/collections/{key}/{scope}"),
        None => format!("/{scope}"),
    };
    let reply = zotero::get(state, link, &path, &query).await.map_err(zot)?;

    let mut text = if format == "bibliography" {
        let doc = dom_query::Document::fragment(reply.body.as_str());
        doc.select(".csl-entry")
            .iter()
            .map(|e| super::collapse(&e.text()))
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        reply.body
    };
    if text.trim().is_empty() {
        text = "Tidak ada item untuk diekspor.".into();
    } else if let Some(total) = reply.total.filter(|_| format != "bibliography") {
        text = format!("{text}\n\n[total item yang cocok: {total}]");
    }
    bounded(text)
}

/// Stable per request content, so a retry is refused by Zotero.
fn write_token(user_id: u64, item: &Value) -> String {
    let digest = Sha256::digest(format!("{user_id}\n{item}").as_bytes());
    hex::encode(&digest[..16])
}

fn creators(kind: &str, list: &[Person]) -> impl Iterator<Item = Value> {
    list.iter().map(move |p| {
        if p.family.is_empty() {
            json!({"creatorType": kind, "name": p.name})
        } else {
            json!({"creatorType": kind, "firstName": p.given, "lastName": p.family})
        }
    })
}

/// Only fields that exist in the Zotero template of the chosen type.
fn zotero_item(work: &Work, collection: Option<&str>) -> Value {
    let item_type = match work.kind.as_str() {
        "journal-article" => "journalArticle",
        "proceedings-article" => "conferencePaper",
        "book" | "monograph" | "edited-book" | "reference-book" => "book",
        "book-chapter" | "book-section" | "book-part" | "reference-entry" => "bookSection",
        "posted-content" => "preprint",
        "report" => "report",
        "dissertation" => "thesis",
        _ => "document",
    };
    let institution = if work.institution.is_empty() {
        &work.publisher
    } else {
        &work.institution
    };
    let pages = if work.pages.is_empty() {
        &work.article_number
    } else {
        &work.pages
    };
    let mut fields: Vec<(&str, &str)> = vec![
        ("title", &work.title),
        ("DOI", &work.doi),
        ("abstractNote", &work.abstract_text),
        ("language", &work.language),
    ];
    fields.extend::<Vec<(&str, &str)>>(match item_type {
        "journalArticle" => vec![
            ("publicationTitle", &work.container),
            ("publisher", &work.publisher),
            ("volume", &work.volume),
            ("issue", &work.issue),
            ("pages", pages),
            ("ISSN", &work.issn),
        ],
        "conferencePaper" => vec![
            ("proceedingsTitle", &work.container),
            ("conferenceName", &work.conference),
            ("publisher", &work.publisher),
            ("volume", &work.volume),
            ("issue", &work.issue),
            ("pages", pages),
            ("ISBN", &work.isbn),
            ("ISSN", &work.issn),
        ],
        "book" => vec![
            ("series", &work.container),
            ("publisher", &work.publisher),
            ("volume", &work.volume),
            ("ISBN", &work.isbn),
        ],
        "bookSection" => vec![
            ("bookTitle", &work.container),
            ("publisher", &work.publisher),
            ("volume", &work.volume),
            ("pages", pages),
            ("ISBN", &work.isbn),
            ("ISSN", &work.issn),
        ],
        "preprint" => vec![("repository", &work.institution)],
        "report" => vec![
            ("institution", institution),
            ("pages", pages),
            ("ISBN", &work.isbn),
            ("ISSN", &work.issn),
        ],
        "thesis" => vec![("university", institution), ("ISBN", &work.isbn)],
        _ => vec![("publisher", &work.publisher)],
    });

    let mut people: Vec<Value> = creators("author", &work.authors).collect();
    if !matches!(item_type, "report" | "thesis") {
        people.extend(creators("editor", &work.editors));
    }
    let mut item = Map::new();
    item.insert("itemType".into(), item_type.into());
    for (name, value) in fields {
        if !value.is_empty() {
            item.insert(name.into(), value.into());
        }
    }
    let date = work.iso_date();
    if !date.is_empty() {
        item.insert("date".into(), date.into());
    }
    item.insert("creators".into(), people.into());
    item.insert("tags".into(), json!([]));
    item.insert("relations".into(), json!({}));
    let collections: Vec<&str> = collection.into_iter().collect();
    item.insert("collections".into(), collections.into());
    item.into()
}

/// The DOI field, or a `DOI:` line in Extra for types added without one.
fn has_doi(data: &Value, doi: &str) -> bool {
    let matches = |s: &str| normalize_doi(s).as_deref() == Some(doi);
    data["DOI"].as_str().is_some_and(matches)
        || data["extra"].as_str().is_some_and(|extra| {
            extra
                .lines()
                .filter_map(|l| l.split_once(':'))
                .any(|(k, v)| k.trim().eq_ignore_ascii_case("doi") && matches(v))
        })
}

/// Zotero has no DOI filter, so search by title and by DOI and compare.
async fn find_by_doi(
    state: &AppState,
    link: &ZoteroLink,
    work: &Work,
) -> Result<Option<String>, String> {
    let searches = [
        (work.doi.as_str(), "everything"),
        (work.title.as_str(), "titleCreatorYear"),
    ];
    for (text, mode) in searches {
        if text.is_empty() {
            continue;
        }
        let query = [
            ("q", clip(text, 200).trim_end_matches("...").to_string()),
            ("qmode", mode.to_string()),
            ("limit", "100".to_string()),
        ];
        let found = zotero::get(state, link, "/items/top", &query)
            .await
            .and_then(|r| r.json())
            .map_err(zot)?;
        let hit = found
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| has_doi(&i["data"], &work.doi))
            .and_then(|i| i["key"].as_str());
        if let Some(key) = hit {
            return Ok(Some(key.to_string()));
        }
    }
    Ok(None)
}

async fn add_by_doi(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let doi = str_arg(args, "doi")
        .and_then(normalize_doi)
        .ok_or("Validasi gagal: doi harus berbentuk 10.xxxx/akhiran.")?;
    let collection = optional_key(args, "collection_key")?;
    let work = match crossref::lookup(state, &doi).await {
        Lookup::Found(work) => *work,
        Lookup::NotFound => {
            return Err("DOI tidak terdaftar di Crossref, jadi tidak ditambahkan.".into());
        }
        Lookup::Unavailable => return Err(crossref::UNAVAILABLE.into()),
    };
    if work.title.is_empty() {
        return Err("Data Crossref tidak memuat judul, jadi item tidak dibuat.".into());
    }
    // A rejected item would still consume the write token.
    if let Some(key) = &collection {
        zotero::get(state, link, &format!("/collections/{key}"), &[])
            .await
            .map_err(zot)?;
    }
    if let Some(key) = find_by_doi(state, link, &work).await? {
        return Ok(ToolCallResult::json_pretty(&json!({
            "status": "already_exists",
            "item_key": key,
            "doi": work.doi,
            "message": "Item dengan DOI ini sudah ada. Tidak ada yang diubah.",
        })));
    }
    let item = zotero_item(&work, collection.as_deref());
    let token = write_token(link.user_id, &item);
    let item_type = item["itemType"].clone();
    let key = zotero::create_item(state, link, &token, item).await?;
    let mut out = json!({
        "status": "created",
        "item_key": key,
        "item_type": item_type,
        "doi": work.doi,
        "title": work.title,
    });
    if let Some(warning) = work.warning() {
        out["warning"] = warning.into();
    }
    Ok(ToolCallResult::json_pretty(&out))
}

/// Plain text to note HTML: everything escaped, blank lines split paragraphs.
fn note_html(text: &str) -> String {
    crate::services::telegram_bot::escape_html(&text.replace("\r\n", "\n"))
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>", p.replace('\n', "<br/>")))
        .collect()
}

async fn add_note(state: &AppState, link: &ZoteroLink, args: &Value) -> ToolResult {
    let parent = required_key(args, "item_key")?;
    let text = str_arg(args, "note").ok_or("Validasi gagal: note wajib diisi.")?;
    if text.chars().count() > 20_000 {
        return Err("Validasi gagal: note maksimal 20000 karakter.".into());
    }
    let entry = zotero::get(state, link, &format!("/items/{parent}"), &[])
        .await
        .and_then(|r| r.json())
        .map_err(zot)?;
    if matches!(
        entry["data"]["itemType"].as_str(),
        Some("note" | "attachment" | "annotation")
    ) {
        return Err(
            "Catatan hanya bisa ditambahkan ke item utama, bukan catatan atau lampiran.".into(),
        );
    }
    let item = json!({
        "itemType": "note",
        "parentItem": parent,
        "note": note_html(text),
        "tags": [],
        "relations": {},
    });
    let token = write_token(link.user_id, &item);
    let key = zotero::create_item(state, link, &token, item).await?;
    Ok(ToolCallResult::json_pretty(&json!({
        "status": "created",
        "note_key": key,
        "item_key": parent,
    })))
}
