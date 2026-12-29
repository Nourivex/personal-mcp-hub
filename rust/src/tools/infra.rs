use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use reqwest::header::HeaderValue;
use rustls_pki_types::ServerName;
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use url::Url;
use x509_parser::prelude::*;

use crate::services::security::{
    FetchError, FetchRequest, SafeFetcher, redirect_target,
};
use crate::principal::Principal;
use crate::services::vault::load_vault;
use crate::state::AppState;
use crate::tools::ToolCallResult;

/// Each target opens its own connections, and guests can call this tool.
const MAX_HEALTH_TARGETS: usize = 20;
const MAX_WEBHOOK_RESPONSE_BYTES: usize = 1024 * 1024;
const EXPAND_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize)]
struct SslInfo {
    valid: bool,
    expires_at: Option<String>,
    days_remaining: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct HealthCheckResult {
    url: String,
    ok: bool,
    status_code: Option<u16>,
    latency_ms: u128,
    ssl: Option<SslInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// `None` when the host is refused by the guard.
async fn check_ssl_certificate(fetcher: &SafeFetcher, url: &Url) -> Option<SslInfo> {
    let failed = |error: String| SslInfo {
        valid: false,
        expires_at: None,
        days_remaining: None,
        error: Some(error),
    };
    // Connect to the validated addresses only, never to the name again.
    let addrs = match fetcher.resolve_checked(url).await {
        Ok(addrs) => addrs,
        Err(FetchError::Blocked(_)) => return None,
        Err(e) => return Some(failed(e.to_string())),
    };
    // IPv6 literals keep their brackets in `host_str`, which SNI does not accept.
    let hostname = url
        .host_str()
        .unwrap_or("")
        .trim_start_matches('[')
        .trim_end_matches(']');
    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let Ok(builder) = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions() else {
        return Some(failed("TLS provider init error".to_string()));
    };
    let config = builder
        .with_root_certificates(root_store)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));

    let Ok(server_name) = ServerName::try_from(hostname.to_string()) else {
        return Some(failed("Invalid server name".to_string()));
    };

    let connect_fut = async {
        let tcp = TcpStream::connect(addrs.as_slice())
            .await
            .map_err(|e| e.to_string())?;
        let tls = connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| e.to_string())?;
        let (_, conn) = tls.get_ref();
        let Some(certs) = conn.peer_certificates() else {
            return Err("No certificate".to_string());
        };
        let Some(first) = certs.first() else {
            return Err("No certificate".to_string());
        };
        let (_, x509) = parse_x509_certificate(first.as_ref())
            .map_err(|e| format!("X509 parse error: {e}"))?;
        let not_after_ts = x509.validity().not_after.timestamp();
        let expires_dt = DateTime::<Utc>::from_timestamp(not_after_ts, 0)
            .unwrap_or_else(Utc::now);
        let days_remaining = (not_after_ts - Utc::now().timestamp()) / 86400;
        Ok::<SslInfo, String>(SslInfo {
            valid: days_remaining >= 0,
            expires_at: Some(expires_dt.to_rfc3339()),
            days_remaining: Some(days_remaining),
            error: None,
        })
    };

    Some(match tokio::time::timeout(Duration::from_secs(5), connect_fut).await {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => failed(e),
        Err(_) => failed("TLS timeout".to_string()),
    })
}

async fn check_single_target(fetcher: &SafeFetcher, target_url: &str) -> HealthCheckResult {
    let start = Instant::now();
    let mut status_code = None;
    let mut ok = false;
    let mut error_msg = None;

    match fetcher.fetch(FetchRequest::get(target_url)).await {
        Ok(res) => {
            status_code = Some(res.status.as_u16());
            ok = res.status.is_success();
        }
        Err(e) => {
            error_msg = Some(e.to_string());
        }
    }

    let latency_ms = start.elapsed().as_millis();
    // Checked independently of the request above: the original host may be fine
    // even when one of its redirects is refused.
    let ssl = match Url::parse(target_url.trim()) {
        Ok(parsed) if parsed.scheme() == "https" => {
            check_ssl_certificate(fetcher, &parsed).await
        }
        _ => None,
    };

    HealthCheckResult {
        url: target_url.to_string(),
        ok,
        status_code,
        latency_ms,
        ssl,
        error: error_msg,
    }
}

pub fn parse_targets_arg(args: &Value) -> Vec<String> {
    if let Some(arr) = args.get("targets").and_then(|v| v.as_array()) {
        return arr
            .iter()
            .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
            .collect();
    }
    if let Some(s) = args.get("targets").and_then(|v| v.as_str()) {
        let trimmed = s.trim();
        if trimmed.starts_with('[') {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(trimmed) {
                return arr
                    .into_iter()
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty())
                    .collect();
            }
        }
        return trimmed
            .split(',')
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
    }
    if let Some(single) = args.get("url").and_then(|v| v.as_str()) {
        let trimmed = single.trim();
        if !trimmed.is_empty() {
            return vec![trimmed.to_string()];
        }
    }
    Vec::new()
}

pub async fn check_services_health(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    check_services_health_with(&SafeFetcher::public(), state, principal, args).await
}

#[doc(hidden)]
pub async fn check_services_health_with(
    fetcher: &SafeFetcher,
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let mut urls = parse_targets_arg(args);
    if urls.len() > MAX_HEALTH_TARGETS {
        return ToolCallResult::error(format!(
            "Validasi gagal: maksimal {MAX_HEALTH_TARGETS} target per panggilan."
        ));
    }

    if urls.is_empty() {
        match load_vault(state.db.as_ref(), principal, &state.env).await {
            Ok(cfg) => urls = cfg.and_then(|c| c.monitored_urls).unwrap_or_default(),
            Err(e) => return ToolCallResult::error(e),
        }
    }

    if urls.is_empty() {
        return ToolCallResult::json_pretty(&serde_json::json!({
            "checked": 0,
            "message": format!(
                "Tidak ada URL target. Berikan parameter targets secara langsung atau atur MONITORED_URLS di {}/dashboard.",
                state.env.public_base_url
            ),
            "results": [],
        }));
    }

    let mut join_set = tokio::task::JoinSet::new();
    for u in urls {
        let fetcher = fetcher.clone();
        join_set.spawn(async move { check_single_target(&fetcher, &u).await });
    }
    let mut results = Vec::new();
    while let Some(res) = join_set.join_next().await {
        match res {
            Ok(r) => results.push(r),
            Err(e) => results.push(HealthCheckResult {
                url: "unknown".to_string(),
                ok: false,
                status_code: None,
                latency_ms: 0,
                ssl: None,
                error: Some(format!("Task error: {e}")),
            }),
        }
    }
    let healthy = results.iter().filter(|r| r.ok).count();

    ToolCallResult::json_pretty(&serde_json::json!({
        "checked": results.len(),
        "healthy": healthy,
        "results": results,
    }))
}

pub async fn trigger_n8n_webhook(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let webhook_path = args
        .get("webhook_path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if webhook_path.is_empty() {
        return ToolCallResult::error("Validasi gagal: webhook_path wajib diisi.");
    }
    let payload = args.get("payload").cloned().unwrap_or_else(|| serde_json::json!({}));

    let cfg = match load_vault(state.db.as_ref(), principal, &state.env).await {
        Ok(c) => c,
        Err(e) => return ToolCallResult::error(e),
    };

    let Some(base_url) = cfg
        .as_ref()
        .and_then(|c| c.n8n_webhook_base_url.as_ref())
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
    else {
        return ToolCallResult::error(format!(
            "Konfigurasi n8n (N8N_WEBHOOK_BASE_URL) belum diisi untuk akun Anda. Silakan atur di {}/dashboard terlebih dahulu.",
            state.env.public_base_url
        ));
    };
    let secret = cfg
        .as_ref()
        .and_then(|c| c.n8n_webhook_secret.as_deref())
        .filter(|s| !s.is_empty());

    post_n8n_webhook(&SafeFetcher::public(), &base_url, webhook_path, secret, &payload).await
}

/// POST to the user's n8n. The secret only ever reaches the origin of `base_url`.
#[doc(hidden)]
pub async fn post_n8n_webhook(
    fetcher: &SafeFetcher,
    base_url: &str,
    webhook_path: &str,
    secret: Option<&str>,
    payload: &Value,
) -> ToolCallResult {
    let base_url = base_url.trim().trim_end_matches('/');
    let clean_path = webhook_path.trim().trim_start_matches('/');
    let target_url = if clean_path.starts_with("http://") || clean_path.starts_with("https://") {
        clean_path.to_string()
    } else if clean_path.starts_with("webhook/") {
        format!("{base_url}/{clean_path}")
    } else {
        format!("{base_url}/webhook/{clean_path}")
    };

    let (Ok(base), Ok(target)) = (Url::parse(base_url), Url::parse(&target_url)) else {
        return ToolCallResult::error(
            "Validasi gagal: N8N_WEBHOOK_BASE_URL atau webhook_path bukan URL yang valid.",
        );
    };
    if base.origin() != target.origin() {
        return ToolCallResult::error(
            "Akses ditolak: webhook_path berupa URL penuh harus memakai origin yang sama dengan N8N_WEBHOOK_BASE_URL.",
        );
    }

    let mut request =
        FetchRequest::get(target_url.as_str()).header("content-type", "application/json");
    request.method = reqwest::Method::POST;
    request.body = Some(payload.to_string().into_bytes());
    request.timeout = Duration::from_secs(15);
    request.max_redirects = 0;
    request.max_body = MAX_WEBHOOK_RESPONSE_BYTES;
    if let Some(secret) = secret {
        let Ok(mut value) = HeaderValue::from_str(secret) else {
            return ToolCallResult::error(
                "Validasi gagal: secret webhook n8n mengandung karakter yang tidak valid.",
            );
        };
        value.set_sensitive(true);
        request.headers.insert("x-webhook-secret", value);
    }

    let res = match fetcher.fetch(request).await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let status_code = res.status.as_u16();
    let ok = res.status.is_success();
    // The webhook already ran, so an unreadable body must not look like a failed call.
    let response_text = res.into_text().unwrap_or_else(|e| e.to_string());
    let parsed_body: Value = serde_json::from_str(&response_text)
        .unwrap_or_else(|_| Value::String(response_text));

    ToolCallResult::json_pretty(&serde_json::json!({
        "url": target_url,
        "status_code": status_code,
        "ok": ok,
        "response": parsed_body,
    }))
}

pub async fn inspect_web_headers(_state: &AppState, args: &Value) -> ToolCallResult {
    inspect_web_headers_with(&SafeFetcher::public(), args).await
}

#[doc(hidden)]
pub async fn inspect_web_headers_with(fetcher: &SafeFetcher, args: &Value) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if url.is_empty() || url::Url::parse(url).is_err() {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL yang valid.");
    }

    let start = Instant::now();
    let res = match fetcher.fetch(FetchRequest::get(url)).await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal menghubungi {url}: {e}")),
    };

    let latency_ms = start.elapsed().as_millis();
    let status_code = res.status.as_u16();
    let final_url = res.final_url.to_string();

    let mut headers_map = serde_json::Map::new();
    for (k, v) in &res.headers {
        if let Ok(val_str) = v.to_str() {
            headers_map.insert(k.as_str().to_string(), Value::String(val_str.to_string()));
        }
    }

    let security_headers = [
        "strict-transport-security",
        "content-security-policy",
        "x-frame-options",
        "x-content-type-options",
        "referrer-policy",
        "permissions-policy",
    ];
    let mut security_summary = serde_json::Map::new();
    for h in security_headers {
        security_summary.insert(h.to_string(), Value::Bool(res.headers.contains_key(h)));
    }

    ToolCallResult::json_pretty(&serde_json::json!({
        "requested_url": url,
        "final_url": final_url,
        "status_code": status_code,
        "latency_ms": latency_ms,
        "security_headers_present": security_summary,
        "headers": headers_map,
    }))
}

pub async fn dns_lookup(state: &AppState, args: &Value) -> ToolCallResult {
    let domain = args
        .get("domain")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .trim();

    if domain.is_empty() || !domain.contains('.') {
        return ToolCallResult::error("Validasi gagal: domain tidak valid (contoh: nour.web.id).");
    }

    let record_type = args
        .get("record_type")
        .and_then(|v| v.as_str())
        .unwrap_or("A")
        .trim()
        .to_uppercase();
    if !matches!(
        record_type.as_str(),
        "A" | "AAAA" | "CNAME" | "MX" | "TXT" | "NS"
    ) {
        return ToolCallResult::error(
            "Validasi gagal: record_type harus A, AAAA, CNAME, MX, TXT, atau NS.",
        );
    }

    let url = format!(
        "https://cloudflare-dns.com/dns-query?name={}&type={}",
        urlencoding::encode(domain),
        urlencoding::encode(&record_type)
    );
    let res = match state
        .http
        .get(&url)
        .header("Accept", "application/dns-json")
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal query DNS: {e}")),
    };

    if !res.status().is_success() {
        return ToolCallResult::error(format!("Cloudflare DoH HTTP {}", res.status().as_u16()));
    }

    let data: Value = match res.json().await {
        Ok(v) => v,
        Err(e) => return ToolCallResult::error(format!("Gagal parse DNS JSON: {e}")),
    };

    let answers: Vec<Value> = data
        .get("Answer")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|a| {
            serde_json::json!({
                "name": a.get("name"),
                "type": a.get("type"),
                "ttl": a.get("TTL"),
                "data": a.get("data"),
            })
        })
        .collect();

    ToolCallResult::json_pretty(&serde_json::json!({
        "domain": domain,
        "record_type": record_type,
        "status": data.get("Status"),
        "count": answers.len(),
        "answers": answers,
    }))
}

pub async fn lookup_ip_info(state: &AppState, args: &Value) -> ToolCallResult {
    let ip = args.get("ip").and_then(|v| v.as_str()).unwrap_or("").trim();
    if ip.is_empty() {
        return ToolCallResult::error("Validasi gagal: parameter 'ip' wajib diisi.");
    }
    // Dot segments would turn the fixed lookup path into "my own IP".
    if ip == "." || ip == ".." {
        return ToolCallResult::error("Validasi gagal: parameter 'ip' tidak valid.");
    }

    let cache_key = format!("ipinfo:{ip}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let mut resolved: Option<Value> = None;

    // 1. Primary: ipwho.is
    let url1 = format!("https://ipwho.is/{}", urlencoding::encode(ip));
    if let Ok(r) = state.http.get(&url1).timeout(Duration::from_secs(8)).send().await {
        if r.status().is_success() {
            if let Ok(v) = r.json::<Value>().await {
                if v.get("success").and_then(|b| b.as_bool()) != Some(false) {
                    resolved = Some(serde_json::json!({
                        "provider": "ipwho.is",
                        "ip": v.get("ip"),
                        "type": v.get("type"),
                        "country": v.get("country"),
                        "country_code": v.get("country_code"),
                        "region": v.get("region"),
                        "city": v.get("city"),
                        "isp": v.get("connection").and_then(|c| c.get("isp")),
                        "org": v.get("connection").and_then(|c| c.get("org")),
                        "asn": v.get("connection").and_then(|c| c.get("asn")),
                        "timezone": v.get("timezone").and_then(|t| t.get("id")),
                    }));
                }
            }
        }
    }

    // 2. Fallback: ipapi.co
    if resolved.is_none() {
        let url2 = format!("https://ipapi.co/{}/json/", urlencoding::encode(ip));
        if let Ok(r) = state.http.get(&url2).timeout(Duration::from_secs(8)).send().await {
            if r.status().is_success() {
                if let Ok(v) = r.json::<Value>().await {
                    if v.get("error").and_then(|b| b.as_bool()) != Some(true) {
                        resolved = Some(serde_json::json!({
                            "provider": "ipapi.co",
                            "ip": v.get("ip"),
                            "type": v.get("version"),
                            "country": v.get("country_name"),
                            "country_code": v.get("country_code"),
                            "region": v.get("region"),
                            "city": v.get("city"),
                            "isp": v.get("org"),
                            "org": v.get("org"),
                            "asn": v.get("asn"),
                            "timezone": v.get("timezone"),
                        }));
                    }
                }
            }
        }
    }

    // 3. Fallback: ip-api.com
    if resolved.is_none() {
        let url3 = format!("http://ip-api.com/json/{}", urlencoding::encode(ip));
        if let Ok(r) = state.http.get(&url3).timeout(Duration::from_secs(8)).send().await {
            if r.status().is_success() {
                if let Ok(v) = r.json::<Value>().await {
                    if v.get("status").and_then(|s| s.as_str()) == Some("success") {
                        resolved = Some(serde_json::json!({
                            "provider": "ip-api.com",
                            "ip": v.get("query"),
                            "country": v.get("country"),
                            "country_code": v.get("countryCode"),
                            "region": v.get("regionName"),
                            "city": v.get("city"),
                            "isp": v.get("isp"),
                            "org": v.get("org"),
                            "asn": v.get("as"),
                            "timezone": v.get("timezone"),
                        }));
                    }
                }
            }
        }
    }

    let Some(final_val) = resolved else {
        return ToolCallResult::error(format!(
            "Gagal lookup IP '{ip}' dari ipwho.is, ipapi.co, dan ip-api.com (kemungkinan rate limit)."
        ));
    };

    let output = serde_json::to_string_pretty(&final_val).unwrap_or_else(|_| "{}".to_string());
    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(600));
    ToolCallResult::text(output)
}

pub async fn expand_short_url(_state: &AppState, args: &Value) -> ToolCallResult {
    expand_short_url_with(&SafeFetcher::public(), args).await
}

#[doc(hidden)]
pub async fn expand_short_url_with(fetcher: &SafeFetcher, args: &Value) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if url.is_empty() || Url::parse(url).is_err() {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL yang valid.");
    }

    match tokio::time::timeout(EXPAND_TIMEOUT, trace_redirects(fetcher, url)).await {
        Ok(Ok((final_url, hops))) => ToolCallResult::json_pretty(&serde_json::json!({
            "original_url": url,
            "final_url": final_url,
            "total_hops": hops.len(),
            "hops": hops,
        })),
        Ok(Err(e)) => ToolCallResult::error(format!("Gagal menelusuri URL: {e}")),
        Err(_) => ToolCallResult::error(format!(
            "Gagal menelusuri URL: {}",
            FetchError::Timeout
        )),
    }
}

/// Walk up to 10 redirects one request at a time so that every hop is reported.
async fn trace_redirects(
    fetcher: &SafeFetcher,
    url: &str,
) -> Result<(String, Vec<Value>), FetchError> {
    let hop = |url: &str, method: reqwest::Method| {
        let mut request = FetchRequest::get(url);
        request.method = method;
        request.timeout = Duration::from_secs(8);
        request.max_redirects = 0;
        fetcher.fetch(request)
    };

    let mut current = url.to_string();
    let mut hops = Vec::new();

    for _ in 0..10 {
        let res = match hop(&current, reqwest::Method::HEAD).await {
            Ok(r) => r,
            Err(e) if e.is_rejected_destination() => return Err(e),
            // Fallback to GET if HEAD fails
            Err(_) => hop(&current, reqwest::Method::GET).await?,
        };

        let status = res.status.as_u16();
        hops.push(serde_json::json!({
            "url": current,
            "status_code": status,
        }));

        if (300..400).contains(&status) {
            if let Some(next) = redirect_target(&res.final_url, &res.headers) {
                current = next.to_string();
                continue;
            }
        }
        break;
    }

    Ok((current, hops))
}
