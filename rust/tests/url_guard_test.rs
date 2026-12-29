//! SSRF guard tests. Everything runs on local servers with a fake resolver, no internet.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{any, get};
use personal_mcp_hub::principal::Principal;
use personal_mcp_hub::config::EnvConfig;
use personal_mcp_hub::services::db::SupabaseDb;
use personal_mcp_hub::services::security::{
    FetchError, FetchRequest, HostResolver, SafeFetcher, is_forbidden_ip,
    validate_public_http_url_syntax,
};
use personal_mcp_hub::state::AppState;
use personal_mcp_hub::tools::{ToolCallResult, infra, news};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
struct FakeDns {
    records: HashMap<String, Vec<IpAddr>>,
    calls: AtomicUsize,
    hang: bool,
}

#[async_trait::async_trait]
impl HostResolver for FakeDns {
    async fn resolve(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.hang {
            std::future::pending::<()>().await;
        }
        self.records
            .get(host)
            .cloned()
            .ok_or_else(|| io::Error::other("no such host"))
    }
}

fn dns(records: &[(&str, &[&str])]) -> Arc<FakeDns> {
    Arc::new(FakeDns {
        records: records
            .iter()
            .map(|(host, ips)| {
                (
                    host.to_string(),
                    ips.iter().map(|ip| ip.parse().unwrap()).collect(),
                )
            })
            .collect(),
        ..Default::default()
    })
}

fn fetcher(dns: Arc<FakeDns>, allowed: &[SocketAddr]) -> SafeFetcher {
    SafeFetcher::for_local_tests(dns, allowed)
}

/// Server that records the headers and hit count of every request.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<HeaderMap>>>);

impl Seen {
    fn hits(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    fn last(&self) -> HeaderMap {
        self.0.lock().unwrap().last().cloned().unwrap()
    }
}

async fn serve(app: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

async fn recorder() -> (SocketAddr, Seen) {
    let seen = Seen::default();
    let s = seen.clone();
    let app = Router::new().fallback(any(move |headers: HeaderMap| {
        let s = s.clone();
        async move {
            s.0.lock().unwrap().push(headers);
            "secret-body"
        }
    }));
    (serve(app).await, seen)
}

async fn redirector(location: String, status: StatusCode) -> (SocketAddr, Seen) {
    let seen = Seen::default();
    let s = seen.clone();
    let app = Router::new().fallback(any(move |headers: HeaderMap| {
        let s = s.clone();
        let location = location.clone();
        async move {
            s.0.lock().unwrap().push(headers);
            (status, [(header::LOCATION, location)]).into_response()
        }
    }));
    (serve(app).await, seen)
}

fn get_req(url: impl Into<String>) -> FetchRequest {
    let mut req = FetchRequest::get(url);
    req.max_redirects = 5;
    req.max_body = 1024;
    req
}

fn text(result: &ToolCallResult) -> &str {
    &result.content[0].text
}

fn test_state() -> Arc<AppState> {
    let env = [
        ("MCP_SECRET_TOKEN", "test_secret_token_1234567890"),
        ("TELEGRAM_BOT_TOKEN", "123:test"),
        ("TELEGRAM_ALLOWED_CHAT_ID", "1"),
        ("TELEGRAM_WEBHOOK_SECRET", "wh_secret_1234"),
        ("SUPABASE_URL", "http://supabase.invalid"),
        ("SUPABASE_SERVICE_ROLE_KEY", "key"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()));
    let env = EnvConfig::from_map(&HashMap::from(env)).unwrap();
    let db = Arc::new(SupabaseDb::new("", "", reqwest::Client::new()));
    AppState::new(env, db, PathBuf::from("../public"))
}

#[test]
fn rejects_special_use_ranges() {
    for ip in [
        "0.1.2.3",
        "10.0.0.1",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.169.254",
        "172.31.0.1",
        "192.0.0.8",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.0.1",
        "198.18.0.1",
        "198.19.255.254",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::127.0.0.1",
        "::8.8.8.8",
        "::ffff:127.0.0.1",
        "::ffff:0:127.0.0.1",
        "64:ff9b::a00:1",
        "64:ff9b:1::1",
        "100::1",
        "2001::1",
        "2001:db8::1",
        "2002:a00:1::1",
        "2002:7f00:1::",
        "3fff::1",
        "5f00::1",
        "fc00::1",
        "fd12::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
    ] {
        assert!(
            is_forbidden_ip(ip.parse().unwrap()),
            "{ip} must be forbidden"
        );
    }
    for ip in [
        "1.1.1.1",
        "8.8.8.8",
        "192.0.1.1",
        "198.17.0.1",
        "198.20.0.1",
        "223.255.255.254",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
        "2002:808:808::1",
    ] {
        assert!(
            !is_forbidden_ip(ip.parse().unwrap()),
            "{ip} must be allowed"
        );
    }
}

#[test]
fn rejects_obfuscated_literals_and_names() {
    for url in [
        "http://127.1/",
        "http://2130706433/",
        "http://0x7f000001/",
        "http://[64:ff9b::7f00:1]/",
        "http://LOCALHOST./",
        "gopher://example.com/",
    ] {
        assert!(validate_public_http_url_syntax(url).is_err(), "{url}");
    }
}

#[tokio::test]
async fn production_fetcher_blocks_loopback() {
    let (addr, seen) = recorder().await;
    let err = SafeFetcher::public()
        .fetch(get_req(format!("http://{addr}/")))
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::Blocked(_)), "{err}");
    assert_eq!(seen.hits(), 0);
}

#[test]
#[should_panic]
fn test_policy_cannot_allow_non_loopback_addresses() {
    fetcher(dns(&[]), &["10.0.0.1:80".parse().unwrap()]);
}

#[tokio::test]
async fn pins_connection_and_resolves_once() {
    let (addr, seen) = recorder().await;
    let resolver = dns(&[("pinned.test", &["127.0.0.1"])]);
    let res = fetcher(resolver.clone(), &[addr])
        .fetch(get_req(format!("http://pinned.test:{}/", addr.port())))
        .await
        .unwrap();
    assert_eq!(res.status.as_u16(), 200);
    assert_eq!(res.body.unwrap(), b"secret-body");
    assert_eq!(seen.hits(), 1);
    assert_eq!(resolver.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn dns_failure_empty_answer_and_timeout_are_errors() {
    let resolver = dns(&[("empty.test", &[])]);
    let f = fetcher(resolver, &[]);
    for url in ["http://missing.test/", "http://empty.test/"] {
        let err = f.fetch(get_req(url)).await.unwrap_err();
        assert!(matches!(err, FetchError::Dns), "{url}: {err}");
    }

    let hanging = Arc::new(FakeDns {
        hang: true,
        ..Default::default()
    });
    let mut req = get_req("http://slow.test/");
    req.timeout = Duration::from_millis(200);
    let err = fetcher(hanging, &[]).fetch(req).await.unwrap_err();
    assert!(
        matches!(err, FetchError::Dns | FetchError::Timeout),
        "{err}"
    );
}

#[tokio::test]
async fn mixed_public_and_private_answers_are_rejected_without_leaking_ips() {
    let (addr, seen) = recorder().await;
    let resolver = dns(&[("mixed.test", &["127.0.0.1", "10.9.8.7"])]);
    let err = fetcher(resolver, &[addr])
        .fetch(get_req(format!("http://mixed.test:{}/", addr.port())))
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::Blocked(_)));
    assert!(!err.to_string().contains("10.9.8.7"));
    assert_eq!(seen.hits(), 0);
}

#[tokio::test]
async fn redirect_to_internal_targets_is_rejected() {
    let (secret, seen) = recorder().await;
    for location in [
        format!("http://{secret}/"),
        format!("http://internal.test:{}/", secret.port()),
        "http://169.254.169.254/latest/meta-data/".to_string(),
        "http://localhost/".to_string(),
        "file:///etc/passwd".to_string(),
    ] {
        let (front, _) = redirector(location.clone(), StatusCode::FOUND).await;
        let resolver = dns(&[("internal.test", &["10.0.0.5"])]);
        let err = fetcher(resolver, &[front])
            .fetch(get_req(format!("http://{front}/")))
            .await
            .unwrap_err();
        assert!(matches!(err, FetchError::Blocked(_)), "{location}: {err}");
        assert!(!err.to_string().contains("10.0.0.5"));
    }
    assert_eq!(seen.hits(), 0);
}

#[tokio::test]
async fn follows_redirects_up_to_the_hop_limit() {
    let (target, seen) = recorder().await;
    let (front, _) = redirector(
        format!("http://{target}/done"),
        StatusCode::MOVED_PERMANENTLY,
    )
    .await;
    let res = fetcher(dns(&[]), &[front, target])
        .fetch(get_req(format!("http://{front}/")))
        .await
        .unwrap();
    assert_eq!(res.final_url.as_str(), format!("http://{target}/done"));
    assert_eq!(seen.hits(), 1);

    let (looper, loop_seen) = redirector("/again".to_string(), StatusCode::FOUND).await;
    let mut req = get_req(format!("http://{looper}/"));
    req.max_redirects = 3;
    let err = fetcher(dns(&[]), &[looper]).fetch(req).await.unwrap_err();
    assert!(matches!(err, FetchError::TooManyRedirects(3)), "{err}");
    assert_eq!(loop_seen.hits(), 4);
}

#[tokio::test]
async fn zero_redirects_returns_the_redirect_response() {
    let (target, seen) = recorder().await;
    let (front, _) = redirector(format!("http://{target}/"), StatusCode::TEMPORARY_REDIRECT).await;
    let mut req = get_req(format!("http://{front}/"));
    req.max_redirects = 0;
    let res = fetcher(dns(&[]), &[front, target])
        .fetch(req)
        .await
        .unwrap();
    assert_eq!(res.status.as_u16(), 307);
    assert_eq!(seen.hits(), 0);
}

#[tokio::test]
async fn cross_origin_redirect_drops_credentials_and_same_origin_keeps_them() {
    let (target, seen) = recorder().await;
    let (front, _) = redirector(format!("http://{target}/"), StatusCode::FOUND).await;
    let secrets = |url: String| {
        let mut req = get_req(url);
        for (name, value) in [
            ("authorization", "Bearer x"),
            ("x-webhook-secret", "s"),
            ("cookie", "c=1"),
            ("accept", "text/html"),
        ] {
            req.headers.insert(name, value.parse().unwrap());
        }
        req
    };
    fetcher(dns(&[]), &[front, target])
        .fetch(secrets(format!("http://{front}/")))
        .await
        .unwrap();
    let got = seen.last();
    assert!(got.get("authorization").is_none());
    assert!(got.get("x-webhook-secret").is_none());
    assert!(got.get("cookie").is_none());
    assert_eq!(got.get("accept").unwrap(), "text/html");

    let same = Seen::default();
    let s = same.clone();
    let app = Router::new()
        .route(
            "/a",
            get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/b")]) }),
        )
        .route(
            "/b",
            get(move |headers: HeaderMap| {
                let s = s.clone();
                async move {
                    s.0.lock().unwrap().push(headers);
                }
            }),
        );
    let addr = serve(app).await;
    fetcher(dns(&[]), &[addr])
        .fetch(secrets(format!("http://{addr}/a")))
        .await
        .unwrap();
    assert_eq!(same.last().get("authorization").unwrap(), "Bearer x");
}

/// Raw server answering with an endless-ish chunked body and no Content-Length.
async fn chunked_server(chunks: usize, stall: bool) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/xml\r\n\r\n";
                let _ = sock.write_all(head.as_bytes()).await;
                for _ in 0..chunks {
                    let chunk = format!("200\r\n{}\r\n", "a".repeat(512));
                    if sock.write_all(chunk.as_bytes()).await.is_err() {
                        return;
                    }
                }
                if stall {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                let _ = sock.write_all(b"0\r\n\r\n").await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn caps_chunked_bodies_and_slow_bodies() {
    let addr = chunked_server(100, false).await;
    let res = fetcher(dns(&[]), &[addr])
        .fetch(get_req(format!("http://{addr}/")))
        .await
        .unwrap();
    assert!(matches!(res.body, Err(FetchError::TooLarge(1024))));

    let addr = chunked_server(1, true).await;
    let mut req = get_req(format!("http://{addr}/"));
    req.timeout = Duration::from_millis(300);
    let res = fetcher(dns(&[]), &[addr]).fetch(req).await.unwrap();
    assert!(matches!(res.body, Err(FetchError::Timeout)));
}

#[tokio::test]
async fn tools_refuse_internal_urls_with_the_production_policy() {
    let state = test_state();
    let (addr, seen) = recorder().await;
    let url = json!({ "url": format!("http://{addr}/") });
    for result in [
        news::fetch_clean_web(&state, &url).await,
        news::fetch_rss_feed(&state, &url).await,
        infra::inspect_web_headers(&state, &url).await,
        infra::expand_short_url(&state, &url).await,
    ] {
        assert_eq!(result.is_error, Some(true), "{}", text(&result));
        assert!(text(&result).contains("Akses ditolak"), "{}", text(&result));
    }
    let health = infra::check_services_health(&state, &Principal::guest(), &url).await;
    let body: Value = serde_json::from_str(text(&health)).unwrap();
    assert_eq!(body["results"][0]["ok"], false);
    assert!(body["results"][0]["ssl"].is_null());
    assert!(
        body["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Akses ditolak")
    );
    assert_eq!(seen.hits(), 0);
}

#[tokio::test]
async fn tools_keep_their_output_shape_through_the_guard() {
    let app = Router::new()
        .route("/s", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/feed")]) }))
        .route(
            "/feed",
            get(|| async {
                "<rss><channel><item><title>Halo</title><link>https://example.com/1</link></item></channel></rss>"
            }),
        );
    let addr = serve(app).await;
    let f = fetcher(dns(&[("site.test", &["127.0.0.1"])]), &[addr]);
    let state = test_state();
    let base = format!("http://site.test:{}", addr.port());
    let args = json!({ "url": format!("{base}/s") });

    let rss = news::fetch_rss_feed_with(&f, &state, &args).await;
    let body: Value = serde_json::from_str(text(&rss)).unwrap();
    assert_eq!(body["items"][0]["title"], "Halo");
    assert_eq!(body["feed_url"], format!("{base}/s"));

    let headers = infra::inspect_web_headers_with(&f, &args).await;
    let body: Value = serde_json::from_str(text(&headers)).unwrap();
    assert_eq!(body["final_url"], format!("{base}/feed"));
    assert_eq!(body["status_code"], 200);

    let expanded = infra::expand_short_url_with(&f, &args).await;
    let body: Value = serde_json::from_str(text(&expanded)).unwrap();
    assert_eq!(body["final_url"], format!("{base}/feed"));
    assert_eq!(body["total_hops"], 2);
}

#[tokio::test]
async fn expand_short_url_checks_every_hop() {
    let (secret, seen) = recorder().await;
    let (second, _) = redirector(format!("http://{secret}/"), StatusCode::FOUND).await;
    let (first, _) = redirector(format!("http://{second}/"), StatusCode::FOUND).await;
    let f = fetcher(dns(&[]), &[first, second]);
    let result =
        infra::expand_short_url_with(&f, &json!({ "url": format!("http://{first}/") })).await;
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("Akses ditolak"));
    assert_eq!(seen.hits(), 0);
}

#[tokio::test]
async fn tls_check_connects_only_to_validated_addresses() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = accepted.clone();
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let resolver = dns(&[("tls.test", &["127.0.0.1"])]);
    let state = test_state();
    let args = json!({ "url": format!("https://tls.test:{}/", addr.port()) });
    let result =
        infra::check_services_health_with(&fetcher(resolver, &[addr]), &state, &Principal::guest(), &args).await;
    let body: Value = serde_json::from_str(text(&result)).unwrap();
    assert_eq!(body["results"][0]["ssl"]["valid"], false);
    // One connection for the HTTP request, one for the certificate check.
    assert_eq!(accepted.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn n8n_secret_only_goes_to_the_configured_origin() {
    let (base, base_seen) = recorder().await;
    let (other, other_seen) = recorder().await;
    let f = fetcher(dns(&[]), &[base, other]);
    let base_url = format!("http://{base}");

    for path in [
        "deploy",
        "webhook/deploy",
        &format!("{base_url}/webhook/deploy"),
    ] {
        let result = infra::post_n8n_webhook(&f, &base_url, path, Some("s3"), &json!({})).await;
        let body: Value = serde_json::from_str(text(&result)).unwrap();
        assert_eq!(body["url"], format!("{base_url}/webhook/deploy"));
        assert_eq!(body["response"], "secret-body");
        assert_eq!(base_seen.last().get("x-webhook-secret").unwrap(), "s3");
    }

    for path in [format!("http://{other}/x"), format!("https://{base}/x")] {
        let result = infra::post_n8n_webhook(&f, &base_url, &path, Some("s3"), &json!({})).await;
        assert_eq!(result.is_error, Some(true), "{path}");
        assert!(text(&result).contains("origin"), "{}", text(&result));
    }
    assert_eq!(other_seen.hits(), 0);
}

#[tokio::test]
async fn n8n_never_follows_redirects_and_validates_the_base_url() {
    let (target, seen) = recorder().await;
    let (front, _) = redirector(format!("http://{target}/"), StatusCode::TEMPORARY_REDIRECT).await;
    let f = fetcher(dns(&[]), &[front, target]);
    let result =
        infra::post_n8n_webhook(&f, &format!("http://{front}"), "x", Some("s"), &json!({})).await;
    let body: Value = serde_json::from_str(text(&result)).unwrap();
    assert_eq!(body["status_code"], 307);
    assert_eq!(body["ok"], false);
    assert_eq!(seen.hits(), 0);

    for base in [
        "http://10.0.0.1:5678",
        "http://n8n.internal",
        "ftp://example.com",
    ] {
        let result =
            infra::post_n8n_webhook(&SafeFetcher::public(), base, "x", Some("s"), &json!({})).await;
        assert_eq!(result.is_error, Some(true), "{base}");
    }
}

#[tokio::test]
async fn fixed_host_tools_reject_values_that_rewrite_the_path() {
    for slug in [
        "../user",
        "a/..",
        "a/b?x=1",
        "a/b#c",
        "a b/c",
        "https://github.com/a/%2e%2e",
    ] {
        assert_eq!(news::parse_github_repo_slug(slug), None, "{slug}");
    }
    assert!(news::parse_github_repo_slug("rust-lang/rust.vim").is_some());

    let state = test_state();
    for dots in [".", ".."] {
        for result in [
            news::check_package_registry(&state, &json!({ "ecosystem": "npm", "package": dots }))
                .await,
            news::fetch_wikipedia_summary(&state, &json!({ "title": dots })).await,
            news::check_package_vulnerabilities(&state, &json!({ "cve_id": dots })).await,
            infra::lookup_ip_info(&state, &json!({ "ip": dots })).await,
        ] {
            assert!(
                text(&result).starts_with("Validasi gagal"),
                "{}",
                text(&result)
            );
        }
    }
}

#[tokio::test]
async fn health_check_rejects_too_many_targets() {
    let state = test_state();
    let targets = |n: usize| json!({ "targets": vec!["http://127.0.0.1:1/"; n] });
    let refused = infra::check_services_health(&state, &Principal::guest(), &targets(21)).await;
    assert_eq!(refused.is_error, Some(true), "{}", text(&refused));
    let accepted = infra::check_services_health(&state, &Principal::guest(), &targets(20)).await;
    let body: Value = serde_json::from_str(text(&accepted)).unwrap();
    assert_eq!(body["results"].as_array().unwrap().len(), 20);
}
