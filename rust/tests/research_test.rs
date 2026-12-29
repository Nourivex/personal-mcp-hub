//! Papers, DOI, SEO audit and Zotero tools. Everything runs on 127.0.0.1.
mod common;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use tower::ServiceExt;

use common::{MockDb, read_body_str, test_env};
use personal_mcp_hub::app::build_router;
use personal_mcp_hub::dashboard::google_login_session;
use personal_mcp_hub::mcp::server::{call_tool, list_tools_json};
use personal_mcp_hub::principal::Principal;
use personal_mcp_hub::research::zotero::ZoteroLink;
use personal_mcp_hub::services::security::{HostResolver, SafeFetcher};
use personal_mcp_hub::services::vault::{
    UserIntegrationConfig, load_vault, save_user_vault_config,
};
use personal_mcp_hub::state::AppState;

const ALICE: &str = "alice@example.com";
const BOB: &str = "bob@example.com";
const KEY: &str = "AbCdEfGhIjKlMnOpQrStUvWx";
const ZOTERO_TOOLS: [&str; 6] = [
    "search_zotero",
    "list_zotero_collections",
    "get_zotero_item",
    "export_zotero_bibliography",
    "add_zotero_by_doi",
    "add_zotero_note",
];

#[derive(Debug, Clone)]
struct Seen {
    method: Method,
    path: String,
    query: HashMap<String, String>,
    headers: HeaderMap,
    body: String,
}

type Reply = Arc<dyn Fn(&Seen) -> Response + Send + Sync>;

#[derive(Clone)]
struct Mock {
    log: Arc<Mutex<Vec<Seen>>>,
    addr: SocketAddr,
}

impl Mock {
    fn seen(&self) -> Vec<Seen> {
        self.log.lock().unwrap().clone()
    }
    fn writes(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|s| s.method == Method::POST)
            .collect()
    }
    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

async fn handle(
    State((log, reply)): State<(Arc<Mutex<Vec<Seen>>>, Reply)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let query = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .into_owned()
        .collect();
    let seen = Seen {
        method,
        path: uri.path().to_string(),
        query,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    log.lock().unwrap().push(seen.clone());
    reply(&seen)
}

async fn mock(reply: impl Fn(&Seen) -> Response + Send + Sync + 'static) -> Mock {
    let log = Arc::new(Mutex::new(Vec::new()));
    let reply: Reply = Arc::new(reply);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .fallback(handle)
        .with_state((log.clone(), reply.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Mock { log, addr }
}

struct FakeDns;

#[async_trait::async_trait]
impl HostResolver for FakeDns {
    async fn resolve(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        match host {
            "site.test" => Ok(vec!["127.0.0.1".parse().unwrap()]),
            "intranet.test" => Ok(vec!["10.0.0.7".parse().unwrap()]),
            _ => Err(io::Error::other("unknown")),
        }
    }
}

struct Hub {
    state: Arc<AppState>,
    db: Arc<MockDb>,
}

fn hub(server: &Mock) -> Hub {
    let db = Arc::new(MockDb::default());
    let mut state = AppState::new(test_env(10_000), db.clone(), PathBuf::from("../public"));
    let research = &mut Arc::get_mut(&mut state).unwrap().research;
    research.openalex_base = server.url();
    research.crossref_base = server.url();
    research.zotero_base = server.url();
    research.fetcher = SafeFetcher::for_local_tests(Arc::new(FakeDns), &[server.addr]);
    Hub { state, db }
}

fn user(hub: &Hub, email: &str) -> Principal {
    Principal::resolve(email, None, &hub.state.env)
}

async fn link(hub: &Hub, email: &str, user_id: u64, can_write: bool) {
    let cfg = UserIntegrationConfig {
        zotero: Some(ZoteroLink {
            api_key: KEY.to_string(),
            user_id,
            can_write,
        }),
        ..Default::default()
    };
    save_user_vault_config(hub.db.as_ref(), email, &cfg, &hub.state.env)
        .await
        .unwrap();
}

async fn run(hub: &Hub, who: &Principal, name: &str, args: Value) -> (bool, String) {
    match call_tool(&hub.state, who, name, &args).await {
        Ok(r) => (r.is_error != Some(true), r.content[0].text.clone()),
        Err((_, message)) => (false, message),
    }
}

async fn listed(hub: &Hub, who: &Principal) -> Vec<String> {
    list_tools_json(&hub.state, who)
        .await
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

fn ok_json(v: Value) -> Response {
    axum::Json(v).into_response()
}

fn work(doi: &str, kind: &str) -> Value {
    json!({"status": "ok", "message": {
        "DOI": doi, "type": kind,
        "title": ["Deep <i>Learning</i> & {Things}"],
        "author": [{"given": "Ada Mary", "family": "Lovelace"}, {"name": "The Consortium"}],
        "container-title": ["Journal of Tests"],
        "publisher": "Test Press",
        "issued": {"date-parts": [[2020, 3]]},
        "volume": "7", "page": "1-9",
        "abstract": "<jats:p>Short <jats:italic>abstract</jats:italic>.</jats:p>"
    }})
}

// ---------- access ----------

#[tokio::test]
async fn zotero_tools_follow_connection_and_write_permission() {
    let server = mock(|_| ok_json(json!([]))).await;
    let hub = hub(&server);
    let guest = Principal::guest();
    let alice = user(&hub, ALICE);

    let names = listed(&hub, &guest).await;
    for t in ["search_papers", "verify_doi", "audit_seo_page"] {
        assert!(names.iter().any(|n| n == t), "{t}");
    }
    for t in ZOTERO_TOOLS {
        assert!(!listed(&hub, &alice).await.iter().any(|n| n == t), "{t}");
        assert!(!run(&hub, &guest, t, json!({})).await.0, "{t}");
    }

    link(&hub, ALICE, 11, false).await;
    let names = listed(&hub, &alice).await;
    for t in &ZOTERO_TOOLS[..4] {
        assert!(names.iter().any(|n| n == t), "{t}");
    }
    for t in &ZOTERO_TOOLS[4..] {
        assert!(!names.iter().any(|n| n == t), "{t}");
    }
    let (ok, text) = run(
        &hub,
        &alice,
        "add_zotero_note",
        json!({"item_key": "ABCD2345", "note": "x"}),
    )
    .await;
    assert!(!ok && text.contains("baca"), "{text}");
    assert!(server.writes().is_empty());

    // Bob never sees Alice's library.
    let bob = user(&hub, BOB);
    assert!(
        !run(&hub, &bob, "search_zotero", json!({"query": "x"}))
            .await
            .0
    );
    assert!(server.seen().is_empty());

    link(&hub, ALICE, 11, true).await;
    let names = listed(&hub, &alice).await;
    for t in ZOTERO_TOOLS {
        assert!(names.iter().any(|n| n == t), "{t}");
    }
}

// ---------- DOI and papers ----------

#[tokio::test]
async fn verify_doi_separates_found_not_found_and_outage() {
    let server = mock(|s| {
        if s.path.contains("missing") {
            (StatusCode::NOT_FOUND, "Resource not found.").into_response()
        } else if s.path.contains("down") {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        } else if s.path.contains("garbled") {
            (StatusCode::OK, "<html>").into_response()
        } else {
            ok_json(work("10.1234/abc", "journal-article"))
        }
    })
    .await;
    let hub = hub(&server);
    let guest = Principal::guest();

    let (ok, text) = run(
        &hub,
        &guest,
        "verify_doi",
        json!({"doi": "https://doi.org/10.1234/ABC"}),
    )
    .await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "found");
    assert_eq!(v["metadata"]["title"], "Deep Learning & {Things}");
    assert!(v["metadata"].get("issue").is_none());
    let bib = v["bibtex"].as_str().unwrap();
    assert!(bib.starts_with("@article{"), "{bib}");
    assert!(
        bib.contains(r"Lovelace, Ada Mary and {The Consortium}"),
        "{bib}"
    );
    assert!(bib.contains(r"\& \{Things\}"), "{bib}");
    assert!(!bib.contains("number ="), "{bib}");
    let apa = v["apa"].as_str().unwrap();
    assert!(
        apa.starts_with("Lovelace, A. M., & The Consortium. (2020)."),
        "{apa}"
    );
    assert!(apa.ends_with("https://doi.org/10.1234/abc"), "{apa}");
    assert_eq!(v["retraction"]["retracted"], false);
    assert_eq!(server.seen()[0].path, "/works/10.1234%2Fabc");
    assert!(!server.seen()[0].query.contains_key("mailto"));

    let (ok, text) = run(
        &hub,
        &guest,
        "verify_doi",
        json!({"doi": "10.1234/missing"}),
    )
    .await;
    assert!(ok, "{text}");
    assert!(
        text.contains("not_found") && text.contains("DataCite"),
        "{text}"
    );

    for doi in ["10.1234/down", "10.1234/garbled"] {
        let (ok, text) = run(&hub, &guest, "verify_doi", json!({"doi": doi})).await;
        assert!(!ok, "{text}");
        assert!(
            text.contains("tidak bisa dihubungi") && !text.contains("not_found"),
            "{text}"
        );
    }
    let before = server.seen().len();
    for bad in ["", "abc", "10.1234/a b", "11.1234/x"] {
        assert!(
            !run(&hub, &guest, "verify_doi", json!({"doi": bad})).await.0,
            "{bad}"
        );
    }
    assert_eq!(server.seen().len(), before);
}

#[tokio::test]
async fn verify_doi_flags_retractions() {
    let server = mock(|_| {
        let mut w = work("10.1234/bad", "journal-article");
        w["message"]["updated-by"] = json!([
            {"DOI": "10.1234/fix", "type": "correction", "source": "publisher"},
            {"DOI": "10.1234/ret", "type": "retraction", "source": "retraction-watch",
             "updated": {"date-parts": [[2010, 2, 6]]}}
        ]);
        ok_json(w)
    })
    .await;
    let hub = hub(&server);
    let (_, text) = run(
        &hub,
        &Principal::guest(),
        "verify_doi",
        json!({"doi": "10.1234/bad"}),
    )
    .await;
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["retraction"]["retracted"], true);
    assert_eq!(v["retraction"]["notices"][1]["doi"], "10.1234/ret");
    assert!(
        v["warning"].as_str().unwrap().contains("RETRAKSI"),
        "{text}"
    );
}

#[tokio::test]
async fn search_papers_builds_a_safe_query_and_bounds_output() {
    let server = mock(|_| {
        ok_json(json!({"meta": {"count": 1}, "results": [{
            "id": "https://openalex.org/W1", "doi": "https://doi.org/10.1/x", "display_name": "A paper",
            "publication_year": 2021, "cited_by_count": 4, "is_retracted": false,
            "authorships": [{"author": {"display_name": "Ada"}}],
            "open_access": {"is_oa": true, "oa_url": "https://example.org/a.pdf"},
            "abstract_inverted_index": {"Hello": [0], "world": [1], "evil": [4000000000u32]}
        }]}))
    })
    .await;
    let hub = hub(&server);
    let guest = Principal::guest();
    let args = json!({"query": "graph&per_page=100", "limit": 500, "year_from": 2019, "year_to": 2022, "open_access_only": true});
    let (ok, text) = run(&hub, &guest, "search_papers", args).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["results"][0]["abstract"], "Hello world");
    let seen = &server.seen()[0];
    assert_eq!(seen.query["search"], "graph&per_page=100");
    assert_eq!(seen.query["per_page"], "25");
    assert_eq!(
        seen.query["filter"],
        "publication_year:2019-2022,is_oa:true"
    );
    assert!(!seen.headers.contains_key("authorization"));
    assert!(
        !run(&hub, &guest, "search_papers", json!({"query": " "}))
            .await
            .0
    );
}

#[tokio::test]
async fn optional_openalex_key_and_crossref_mailto_are_sent_only_when_set() {
    let server = mock(|s| {
        if s.path == "/works" {
            (StatusCode::TOO_MANY_REQUESTS, "quota").into_response()
        } else {
            ok_json(work("10.1234/abc", "journal-article"))
        }
    })
    .await;
    let mut env = test_env(100);
    env.openalex_api_key = "oa-secret-value".into();
    env.crossref_mailto = "ops@example.com".into();
    let db = Arc::new(MockDb::default());
    let mut state = AppState::new(env, db.clone(), PathBuf::from("../public"));
    let research = &mut Arc::get_mut(&mut state).unwrap().research;
    research.openalex_base = server.url();
    research.crossref_base = server.url();
    let hub = Hub { state, db };
    let (ok, text) = run(
        &hub,
        &Principal::guest(),
        "search_papers",
        json!({"query": "x"}),
    )
    .await;
    assert!(!ok && !text.contains("oa-secret-value"), "{text}");
    run(
        &hub,
        &Principal::guest(),
        "verify_doi",
        json!({"doi": "10.1234/abc"}),
    )
    .await;
    let seen = server.seen();
    assert_eq!(seen[0].headers["authorization"], "Bearer oa-secret-value");
    assert!(!seen[0].query.contains_key("api_key"));
    assert_eq!(seen[1].query["mailto"], "ops@example.com");
}

// ---------- SEO ----------

const PAGE: &str = r#"<!doctype html><html lang="id"><head><title>Judul Halaman Contoh</title>
<meta name="description" content="Deskripsi"><link rel="canonical" href="/kanonik">
<meta name="viewport" content="width=device-width"><meta property="og:title" content="OG">
<meta name="twitter:card" content="summary">
<script type="application/ld+json">{"@context":"https://schema.org","@type":"Article"}</script>
<script type="application/ld+json">{broken</script></head>
<body><h1>Satu</h1><div><p>unclosed<h1>Dua</body>"#;

#[tokio::test]
async fn audit_seo_reads_page_robots_and_sitemap() {
    let server = mock(|s| match s.path.as_str() {
        "/robots.txt" => "User-agent: *\nDisallow: /privat\n".into_response(),
        "/sitemap.xml" => {
            "<urlset><url><loc>a</loc></url><url><loc>b</loc></url></urlset>".into_response()
        }
        _ => ([(header::CONTENT_TYPE, "text/html")], PAGE).into_response(),
    })
    .await;
    let hub = hub(&server);
    let url = format!("http://site.test:{}/privat/a", server.addr.port());
    let (ok, text) = run(
        &hub,
        &Principal::guest(),
        "audit_seo_page",
        json!({"url": url}),
    )
    .await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["title"]["text"], "Judul Halaman Contoh");
    assert_eq!(v["lang"], "id");
    assert_eq!(v["h1"]["count"], 2);
    assert_eq!(v["open_graph"]["og:title"], "OG");
    assert_eq!(v["twitter"]["twitter:card"], "summary");
    assert!(v["canonical"].as_str().unwrap().ends_with("/kanonik"));
    assert_eq!(v["json_ld"]["valid"], 1);
    assert_eq!(v["json_ld"]["invalid"], 1);
    assert_eq!(v["json_ld"]["types"][0], "Article");
    assert_eq!(v["robots_txt"]["blocks_this_path"], true);
    assert_eq!(v["sitemap"]["url_count"], 2);
}

#[tokio::test]
async fn audit_seo_refuses_internal_targets_and_survives_hostile_html() {
    let server = mock(|s| match s.path.as_str() {
        "/deep" => (
            [(header::CONTENT_TYPE, "text/html")],
            "<div>".repeat(190_000),
        )
            .into_response(),
        "/hop" => (
            StatusCode::FOUND,
            [(header::LOCATION, "http://intranet.test/")],
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    })
    .await;
    let hub = hub(&server);
    let guest = Principal::guest();
    let base = format!("http://site.test:{}", server.addr.port());
    for url in [
        "http://127.0.0.1:1/",
        "http://intranet.test/",
        &format!("{base}/hop"),
    ] {
        let (ok, text) = run(&hub, &guest, "audit_seo_page", json!({"url": url})).await;
        assert!(!ok && text.contains("ditolak"), "{url}: {text}");
    }
    let started = std::time::Instant::now();
    let (ok, text) = run(
        &hub,
        &guest,
        "audit_seo_page",
        json!({"url": format!("{base}/deep")}),
    )
    .await;
    assert!(ok && text.len() < 20_000, "{text}");
    assert!(started.elapsed().as_secs() < 30);
}

// ---------- Zotero reads ----------

#[tokio::test]
async fn zotero_reads_use_headers_user_library_and_validated_keys() {
    let server = mock(|s| {
        if s.path.ends_with("/children") {
            ok_json(json!([
                {"key": "NOTE2345", "data": {"itemType": "note", "note": "<p>Isi <b>catatan</b></p>"}},
                {"key": "FILE2345", "data": {"itemType": "attachment", "title": "PDF", "contentType": "application/pdf"}}
            ]))
        } else if s.path.ends_with("/items/ABCD2345") {
            ok_json(json!({"key": "ABCD2345", "data": {"itemType": "book", "title": "Buku", "DOI": "10.1/z"}}))
        } else if s.query.get("format").map(String::as_str) == Some("bib") {
            "<div class=\"csl-bib-body\"><div class=\"csl-entry\">Ada. (2020). <i>Buku</i>.</div></div>".into_response()
        } else if s.query.get("format").map(String::as_str) == Some("ris") {
            "TY  - BOOK\nER  - \n".into_response()
        } else if s.path.contains("collections") {
            ok_json(json!([{"key": "COLL2345", "data": {"name": "Skripsi", "parentCollection": false}, "meta": {"numItems": 3}}]))
        } else {
            ok_json(json!([{"key": "ABCD2345", "data": {"itemType": "book", "title": "Buku"}}]))
        }
    })
    .await;
    let hub = hub(&server);
    link(&hub, ALICE, 11, false).await;
    let alice = user(&hub, ALICE);

    let (ok, text) = run(
        &hub,
        &alice,
        "search_zotero",
        json!({"query": "a b", "full_text": true, "tag": "x&y"}),
    )
    .await;
    assert!(ok && text.contains("ABCD2345"), "{text}");
    let (ok, text) = run(&hub, &alice, "list_zotero_collections", json!({})).await;
    assert!(ok && text.contains("Skripsi"), "{text}");
    run(
        &hub,
        &alice,
        "list_zotero_collections",
        json!({"parent_key": "COLL2345"}),
    )
    .await;
    let (ok, text) = run(
        &hub,
        &alice,
        "get_zotero_item",
        json!({"item_key": "ABCD2345"}),
    )
    .await;
    assert!(
        ok && text.contains("Isi catatan") && text.contains("application/pdf"),
        "{text}"
    );
    let (ok, text) = run(
        &hub,
        &alice,
        "export_zotero_bibliography",
        json!({"item_keys": ["ABCD2345"]}),
    )
    .await;
    assert!(
        ok && text.contains("Ada. (2020). Buku.") && !text.contains("<i>"),
        "{text}"
    );
    let (ok, text) = run(
        &hub,
        &alice,
        "export_zotero_bibliography",
        json!({"format": "ris", "collection_key": "COLL2345"}),
    )
    .await;
    assert!(ok && text.contains("TY  - BOOK"), "{text}");

    let seen = server.seen();
    for s in &seen {
        assert!(s.path.starts_with("/users/11/"), "{}", s.path);
        assert_eq!(s.headers["zotero-api-key"], KEY);
        assert_eq!(s.headers["zotero-api-version"], "3");
        assert!(!s.query.values().any(|v| v.contains(KEY)));
    }
    assert_eq!(seen[0].path, "/users/11/items/top");
    assert_eq!(seen[0].query["qmode"], "everything");
    assert_eq!(seen[0].query["tag"], "x&y");
    assert_eq!(seen[2].path, "/users/11/collections/COLL2345/collections");
    let export = seen.last().unwrap();
    assert_eq!(export.path, "/users/11/collections/COLL2345/items/top");
    assert_eq!(export.query["limit"], "50");

    let before = server.seen().len();
    for (tool, args) in [
        ("get_zotero_item", json!({"item_key": "../keys"})),
        ("get_zotero_item", json!({"item_key": "ABCD2345?x=1"})),
        ("search_zotero", json!({"collection_key": "a/b"})),
        ("search_zotero", json!({"item_type": "book&q=1"})),
        (
            "list_zotero_collections",
            json!({"parent_key": "../../groups"}),
        ),
        (
            "export_zotero_bibliography",
            json!({"style": "http://evil.test/x.csl"}),
        ),
        ("export_zotero_bibliography", json!({"format": "atom"})),
        (
            "export_zotero_bibliography",
            json!({"item_keys": ["ABCD2345,EFGH2345"]}),
        ),
    ] {
        assert!(
            !run(&hub, &alice, tool, args.clone()).await.0,
            "{tool} {args}"
        );
    }
    assert_eq!(server.seen().len(), before);
}

#[tokio::test]
async fn zotero_throttle_is_honoured_per_account() {
    let server = mock(|s| {
        if s.path.starts_with("/users/11/") {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, "120")],
            )
                .into_response()
        } else {
            ok_json(json!([]))
        }
    })
    .await;
    let hub = hub(&server);
    link(&hub, ALICE, 11, false).await;
    link(&hub, BOB, 22, false).await;
    for _ in 0..2 {
        let (ok, text) = run(&hub, &user(&hub, ALICE), "search_zotero", json!({})).await;
        assert!(
            !ok && text.contains("detik") && !text.contains(KEY),
            "{text}"
        );
    }
    assert_eq!(server.seen().len(), 1);
    assert!(
        run(&hub, &user(&hub, BOB), "search_zotero", json!({}))
            .await
            .0
    );
}

// ---------- Zotero writes ----------

async fn library(existing_doi: Option<&'static str>, fail: bool) -> Mock {
    let tokens: Mutex<Vec<String>> = Mutex::default();
    mock(move |s| {
        if s.path.starts_with("/works/") {
            if s.path.contains("missing") {
                return StatusCode::NOT_FOUND.into_response();
            }
            if s.path.contains("down") {
                return StatusCode::BAD_GATEWAY.into_response();
            }
            let kind = if s.path.contains("odd") { "hologram" } else { "journal-article" };
            return ok_json(work("10.1234/abc", kind));
        }
        if s.method == Method::POST {
            let token = s.headers["zotero-write-token"].to_str().unwrap().to_string();
            let mut used = tokens.lock().unwrap();
            if used.contains(&token) {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            used.push(token);
            return ok_json(if fail {
                json!({"success": {}, "failed": {"0": {"code": 400, "message": "bad field"}}})
            } else {
                json!({"success": {"0": "NEWW2345"}, "failed": {}})
            });
        }
        if s.path.ends_with("/items/ABCD2345") {
            return ok_json(json!({"key": "ABCD2345", "data": {"itemType": "book", "title": "Buku"}}));
        }
        if s.path.contains("/collections/") {
            return if s.path.ends_with("COLL2345") {
                ok_json(json!({"key": "COLL2345", "data": {"name": "c"}}))
            } else {
                StatusCode::NOT_FOUND.into_response()
            };
        }
        match existing_doi {
            Some(doi) => ok_json(json!([{"key": "OLDD2345", "data": {"itemType": "journalArticle", "title": "t", "DOI": doi}}])),
            None => ok_json(json!([])),
        }
    })
    .await
}

#[tokio::test]
async fn add_by_doi_maps_metadata_and_never_creates_twice() {
    let server = library(None, false).await;
    let hub = hub(&server);
    link(&hub, ALICE, 11, true).await;
    let alice = user(&hub, ALICE);
    let args = json!({"doi": "doi:10.1234/ABC", "collection_key": "COLL2345"});

    let (ok, text) = run(&hub, &alice, "add_zotero_by_doi", args.clone()).await;
    assert!(ok && text.contains("NEWW2345"), "{text}");
    let write = server.writes().remove(0);
    assert_eq!(write.path, "/users/11/items");
    assert_eq!(write.headers["zotero-write-token"].len(), 32);
    let item = &serde_json::from_str::<Value>(&write.body).unwrap()[0];
    assert_eq!(item["itemType"], "journalArticle");
    assert_eq!(item["DOI"], "10.1234/abc");
    assert_eq!(item["publicationTitle"], "Journal of Tests");
    assert_eq!(item["date"], "2020-03");
    assert_eq!(item["collections"], json!(["COLL2345"]));
    assert_eq!(
        item["creators"][0],
        json!({"creatorType": "author", "firstName": "Ada Mary", "lastName": "Lovelace"})
    );
    assert_eq!(
        item["creators"][1],
        json!({"creatorType": "author", "name": "The Consortium"})
    );
    assert!(item.get("issue").is_none());

    // A retry reuses the token, which Zotero refuses.
    let (ok, text) = run(&hub, &alice, "add_zotero_by_doi", args).await;
    assert!(!ok && text.contains("tidak dibuat ulang"), "{text}");
    assert_eq!(
        server.writes()[1].headers["zotero-write-token"],
        write.headers["zotero-write-token"]
    );

    // Unknown Crossref types become a generic document with valid fields only.
    run(
        &hub,
        &alice,
        "add_zotero_by_doi",
        json!({"doi": "10.1234/odd"}),
    )
    .await;
    let item = serde_json::from_str::<Value>(&server.writes()[2].body).unwrap()[0].clone();
    assert_eq!(item["itemType"], "document");
    assert!(item.get("publicationTitle").is_none() && item.get("volume").is_none());

    let before = server.writes().len();
    for bad in [
        json!({"doi": "10.1234/missing"}),
        json!({"doi": "10.1234/down"}),
        json!({"doi": "10.1234/abc", "collection_key": "ZZZZ2345"}),
    ] {
        assert!(
            !run(&hub, &alice, "add_zotero_by_doi", bad.clone()).await.0,
            "{bad}"
        );
    }
    assert_eq!(server.writes().len(), before);
}

#[tokio::test]
async fn add_by_doi_detects_duplicates_and_item_failures() {
    let server = library(Some("https://doi.org/10.1234/ABC"), false).await;
    let hub1 = hub(&server);
    link(&hub1, ALICE, 11, true).await;
    let (ok, text) = run(
        &hub1,
        &user(&hub1, ALICE),
        "add_zotero_by_doi",
        json!({"doi": "10.1234/abc"}),
    )
    .await;
    assert!(
        ok && text.contains("already_exists") && text.contains("OLDD2345"),
        "{text}"
    );
    assert!(server.writes().is_empty());

    let server = library(None, true).await;
    let hub2 = hub(&server);
    link(&hub2, ALICE, 11, true).await;
    let (ok, text) = run(
        &hub2,
        &user(&hub2, ALICE),
        "add_zotero_by_doi",
        json!({"doi": "10.1234/abc"}),
    )
    .await;
    assert!(!ok && text.contains("bad field"), "{text}");
}

#[tokio::test]
async fn add_note_escapes_html() {
    let server = library(None, false).await;
    let hub = hub(&server);
    link(&hub, ALICE, 11, true).await;
    let note = "<script>alert(1)</script> & \"x\"\nbaris\n\nparagraf";
    let (ok, text) = run(
        &hub,
        &user(&hub, ALICE),
        "add_zotero_note",
        json!({"item_key": "ABCD2345", "note": note}),
    )
    .await;
    assert!(ok, "{text}");
    let item = serde_json::from_str::<Value>(&server.writes()[0].body).unwrap()[0].clone();
    assert_eq!(item["itemType"], "note");
    assert_eq!(item["parentItem"], "ABCD2345");
    assert_eq!(
        item["note"],
        "<p>&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;x&quot;<br/>baris</p><p>paragraf</p>"
    );
}

// ---------- dashboard ----------

fn cookie(hub: &Hub, email: &str) -> String {
    let claims = json!({"email": email, "email_verified": true}).to_string();
    let id_token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims));
    let (_, session) = google_login_session(&id_token, &hub.state.env).unwrap();
    format!("mcp_pub_session={session}")
}

async fn post(hub: &Hub, uri: &str, cookie: &str, body: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = build_router(hub.state.clone()).oneshot(req).await.unwrap();
    (resp.status(), read_body_str(resp).await)
}

async fn stored(hub: &Hub, email: &str) -> Option<ZoteroLink> {
    load_vault(hub.db.as_ref(), &user(hub, email), &hub.state.env)
        .await
        .unwrap()
        .and_then(|c| c.zotero)
}

#[tokio::test]
async fn dashboard_validates_keeps_tests_and_disconnects_the_key() {
    let server = mock(|s| {
        if s.headers["zotero-api-key"] == KEY {
            ok_json(json!({"key": KEY, "userID": 77, "access": {"user": {"library": true, "write": true}}}))
        } else {
            StatusCode::FORBIDDEN.into_response()
        }
    })
    .await;
    let hub = hub(&server);
    let c = cookie(&hub, ALICE);

    let (status, text) = post(
        &hub,
        "/dashboard/zotero",
        &c,
        &format!("zotero_api_key={KEY}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(!text.contains(KEY));
    let saved = stored(&hub, ALICE).await.unwrap();
    assert_eq!((saved.user_id, saved.can_write), (77, true));
    assert_eq!(server.seen()[0].path, "/keys/current");

    // A rejected or malformed key, an empty field and a general save all keep it.
    let (status, text) = post(
        &hub,
        "/dashboard/zotero",
        &c,
        "zotero_api_key=WrongKeyWrongKey12345678",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{text}");
    post(&hub, "/dashboard/zotero", &c, "zotero_api_key=bad%0Akey").await;
    post(&hub, "/dashboard/zotero", &c, "zotero_api_key=").await;
    post(&hub, "/dashboard/config", &c, "telegram_chat_id=1").await;
    assert_eq!(stored(&hub, ALICE).await.unwrap().api_key, KEY);

    let (status, _) = post(&hub, "/dashboard/zotero/test", &c, "").await;
    assert_eq!(status, StatusCode::OK);

    let req = Request::builder()
        .uri("/dashboard")
        .header(header::COOKIE, &c)
        .body(Body::empty())
        .unwrap();
    let page = read_body_str(build_router(hub.state.clone()).oneshot(req).await.unwrap()).await;
    assert!(page.contains("integration-zotero") && page.contains("UvWx") && !page.contains(KEY));

    post(&hub, "/dashboard/zotero/disconnect", &c, "").await;
    assert!(stored(&hub, ALICE).await.is_none());
    assert_eq!(
        post(&hub, "/dashboard/zotero", "", "").await.0,
        StatusCode::UNAUTHORIZED
    );
}
