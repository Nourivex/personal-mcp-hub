use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use rustls_pki_types::ServerName;
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use x509_parser::prelude::*;

use crate::services::vault::get_user_vault_config;
use crate::state::AppState;
use crate::tools::ToolCallResult;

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

async fn check_ssl_certificate(hostname: &str, port: u16) -> SslInfo {
    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let Ok(builder) = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions() else {
        return SslInfo {
            valid: false,
            expires_at: None,
            days_remaining: None,
            error: Some("TLS provider init error".to_string()),
        };
    };
    let config = builder
        .with_root_certificates(root_store)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));

    let Ok(server_name) = ServerName::try_from(hostname.to_string()) else {
        return SslInfo {
            valid: false,
            expires_at: None,
            days_remaining: None,
            error: Some("Invalid server name".to_string()),
        };
    };

    let addr = format!("{hostname}:{port}");
    let connect_fut = async {
        let tcp = TcpStream::connect(&addr)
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

    match tokio::time::timeout(Duration::from_secs(5), connect_fut).await {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => SslInfo {
            valid: false,
            expires_at: None,
            days_remaining: None,
            error: Some(e),
        },
        Err(_) => SslInfo {
            valid: false,
            expires_at: None,
            days_remaining: None,
            error: Some("TLS timeout".to_string()),
        },
    }
}

async fn check_single_target(client: &reqwest::Client, target_url: &str) -> HealthCheckResult {
    let start = Instant::now();
    let mut status_code = None;
    let mut ok = false;
    let mut error_msg = None;

    match client
        .get(target_url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(res) => {
            status_code = Some(res.status().as_u16());
            ok = res.status().is_success();
        }
        Err(e) => {
            error_msg = Some(e.to_string());
        }
    }

    let latency_ms = start.elapsed().as_millis();
    let ssl = if let Ok(parsed) = url::Url::parse(target_url) {
        if parsed.scheme() == "https" {
            if let Some(host) = parsed.host_str() {
                let port = parsed.port().unwrap_or(443);
                Some(check_ssl_certificate(host, port).await)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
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
    user_id: Option<&str>,
    args: &Value,
) -> ToolCallResult {
    let mut urls = parse_targets_arg(args);

    if urls.is_empty() && user_id.is_some() {
        if let Ok(Some(cfg)) =
            get_user_vault_config(state.db.as_ref(), user_id, &state.env).await
        {
            urls = cfg.monitored_urls.unwrap_or_default();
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
        let client = state.http.clone();
        join_set.spawn(async move { check_single_target(&client, &u).await });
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
    user_id: Option<&str>,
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

    let cfg = match get_user_vault_config(state.db.as_ref(), user_id, &state.env).await {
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

    let clean_path = webhook_path.trim_start_matches('/');
    let target_url = if clean_path.starts_with("http://") || clean_path.starts_with("https://") {
        clean_path.to_string()
    } else if clean_path.starts_with("webhook/") {
        format!("{base_url}/{clean_path}")
    } else {
        format!("{base_url}/webhook/{clean_path}")
    };

    let mut req = state
        .http
        .post(&target_url)
        .timeout(Duration::from_secs(15))
        .json(&payload);

    if let Some(sec) = cfg
        .as_ref()
        .and_then(|c| c.n8n_webhook_secret.as_ref())
        .filter(|s| !s.is_empty())
    {
        req = req.header("X-Webhook-Secret", sec);
    }

    let res = match req.send().await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let status_code = res.status().as_u16();
    let ok = res.status().is_success();
    let response_text = res.text().await.unwrap_or_default();
    let parsed_body: Value = serde_json::from_str(&response_text)
        .unwrap_or_else(|_| Value::String(response_text));

    ToolCallResult::json_pretty(&serde_json::json!({
        "url": target_url,
        "status_code": status_code,
        "ok": ok,
        "response": parsed_body,
    }))
}

pub async fn inspect_web_headers(state: &AppState, args: &Value) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if url.is_empty() || url::Url::parse(url).is_err() {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL yang valid.");
    }

    let start = Instant::now();
    let res = match state
        .http
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal menghubungi {url}: {e}")),
    };

    let latency_ms = start.elapsed().as_millis();
    let status_code = res.status().as_u16();
    let final_url = res.url().to_string();

    let mut headers_map = serde_json::Map::new();
    for (k, v) in res.headers() {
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
        security_summary.insert(h.to_string(), Value::Bool(res.headers().contains_key(h)));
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

pub async fn expand_short_url(state: &AppState, args: &Value) -> ToolCallResult {
    let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if url.is_empty() || url::Url::parse(url).is_err() {
        return ToolCallResult::error("Validasi gagal: url harus berupa URL yang valid.");
    }

    let no_redirect_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PersonalMcpHub/1.0")
        .build()
        .unwrap_or_else(|_| state.http.clone());

    let mut current = url.to_string();
    let mut hops = Vec::new();

    for _ in 0..10 {
        let res = match no_redirect_client
            .head(&current)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => {
                // Fallback to GET if HEAD fails
                match no_redirect_client
                    .get(&current)
                    .timeout(Duration::from_secs(8))
                    .send()
                    .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        return ToolCallResult::error(format!("Gagal menelusuri URL: {e}"));
                    }
                }
            }
        };

        let status = res.status().as_u16();
        let location = res
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(String::from);

        hops.push(serde_json::json!({
            "url": current,
            "status_code": status,
        }));

        if (300..400).contains(&status) {
            if let Some(loc) = location {
                let next_url = if let Ok(base) = url::Url::parse(&current) {
                    base.join(&loc).map(|u| u.to_string()).unwrap_or(loc)
                } else {
                    loc
                };
                current = next_url;
                continue;
            }
        }
        break;
    }

    ToolCallResult::json_pretty(&serde_json::json!({
        "original_url": url,
        "final_url": current,
        "total_hops": hops.len(),
        "hops": hops,
    }))
}
