use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderName, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use tower_http::cors::{Any, CorsLayer};

use crate::dashboard::dashboard_routes;
use crate::mcp::transport::{
    AuthExtension, handle_mcp_delete, handle_mcp_get, handle_mcp_post, handle_sse_connect,
    handle_sse_message,
};
use crate::oauth::{oauth_routes, resolve_bearer_principal, timing_safe_equal_str};
use crate::principal::Principal;
use crate::public_page::{
    render_legal_page, render_public_home_page, render_robots, render_sitemap,
};
use crate::services::public_catalog::{UsageLogEntry, detect_client_label};
use crate::services::rate_limit::{RateLimitResult, extract_client_ip, hash_ip};
use crate::services::telegram_bot::{TelegramUpdatePayload, handle_telegram_webhook_update};
use crate::state::AppState;

async fn home_handler(State(state): State<Arc<AppState>>) -> Response {
    home(&state, false).await
}

async fn home_id_handler(State(state): State<Arc<AppState>>) -> Response {
    home(&state, true).await
}

async fn home(state: &AppState, indonesian: bool) -> Response {
    let mem_total = state.usage.summary().total_requests;
    let (persistent_total, unique_users) = if let Some(cached) = state.cache.get("stats:persistent") {
        let parts: Vec<&str> = cached.split(':').collect();
        if parts.len() == 2 {
            (
                parts[0].parse::<u64>().unwrap_or(mem_total),
                parts[1].parse::<u64>().unwrap_or(0),
            )
        } else {
            (mem_total, 0)
        }
    } else {
        match state.db.get_persistent_usage_stats().await {
            Ok((total, uniq)) => {
                let effective_total = total.max(mem_total);
                state.cache.set(
                    "stats:persistent",
                    format!("{effective_total}:{uniq}"),
                    std::time::Duration::from_secs(30),
                );
                (effective_total, uniq)
            }
            Err(_) => (mem_total, 0),
        }
    };

    Html(render_public_home_page(
        state,
        persistent_total,
        unique_users,
        indonesian,
    ))
    .into_response()
}

async fn privacy_handler(State(state): State<Arc<AppState>>) -> Response {
    Html(render_legal_page(&state.env.public_base_url, true)).into_response()
}

async fn terms_handler(State(state): State<Arc<AppState>>) -> Response {
    Html(render_legal_page(&state.env.public_base_url, false)).into_response()
}

async fn robots_handler(State(state): State<Arc<AppState>>) -> Response {
    render_robots(&state.env.public_base_url).into_response()
}

async fn sitemap_handler(State(state): State<Arc<AppState>>) -> Response {
    let xml = render_sitemap(&state.env.public_base_url);
    ([(header::CONTENT_TYPE, "application/xml; charset=utf-8")], xml).into_response()
}

async fn og_png(State(state): State<Arc<AppState>>) -> Response {
    serve_public_asset(&state, "og.png", "image/png").await
}

async fn health_handler() -> Response {
    Json(serde_json::json!({
        "status": "ok",
        "service": "personal-mcp-hub",
        "mode": "public-gateway",
        "timestamp": Utc::now().to_rfc3339(),
    }))
    .into_response()
}

async fn serve_public_asset(state: &AppState, filename: &str, content_type: &str) -> Response {
    let path = state.public_dir.join(filename);
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "public, max-age=86400"),
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

async fn icon_png(State(state): State<Arc<AppState>>) -> Response {
    serve_public_asset(&state, "icon.png", "image/png").await
}

async fn icon_svg(State(state): State<Arc<AppState>>) -> Response {
    serve_public_asset(&state, "icon.svg", "image/svg+xml").await
}

async fn favicon_ico(State(state): State<Arc<AppState>>) -> Response {
    serve_public_asset(&state, "favicon.ico", "image/x-icon").await
}

async fn font(State(state): State<Arc<AppState>>) -> Response {
    serve_public_asset(&state, "fonts/plus-jakarta-sans.woff2", "font/woff2").await
}

/// What every usage record of one request shares.
struct RequestInfo {
    method: String,
    client: String,
    ip_hash: String,
}

fn record_usage(
    state: &AppState,
    info: RequestInfo,
    auth_mode: &'static str,
    status_code: u16,
    duration_ms: Option<u128>,
) {
    state.usage.record(UsageLogEntry {
        timestamp: Utc::now().to_rfc3339(),
        method: info.method.clone(),
        client: info.client,
        auth_mode: auth_mode.to_string(),
        ip_hash: info.ip_hash.clone(),
        status_code,
        detail: None,
        duration_ms,
    });
    let db = state.db.clone();
    tokio::spawn(async move {
        let _ = db
            .insert_usage_log(&info.method, auth_mode, &info.ip_hash, status_code)
            .await;
    });
}

fn too_many_requests(
    state: &AppState,
    info: RequestInfo,
    auth_mode: &'static str,
    rl: &RateLimitResult,
) -> Response {
    record_usage(state, info, auth_mode, 429, None);
    let mut resp = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(serde_json::json!({
            "error": "Too Many Requests: Rate limit exceeded",
            "retry_after_seconds": rl.retry_after_seconds,
        })),
    )
        .into_response();
    attach_rl_headers(resp.headers_mut(), rl);
    if let Ok(hv) = rl.retry_after_seconds.to_string().parse() {
        resp.headers_mut().insert(header::RETRY_AFTER, hv);
    }
    resp
}

async fn mcp_guard_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let ip = extract_client_ip(req.headers());
    let info = RequestInfo {
        method: format!("{} {}", req.method(), req.uri().path()),
        client: detect_client_label(
            req.headers()
                .get(header::USER_AGENT)
                .and_then(|v| v.to_str().ok()),
        ),
        ip_hash: hash_ip(&ip),
    };
    let max = state.env.mcp_rate_limit_max;
    let window = state.env.mcp_rate_limit_window_ms;

    let auth_header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let req_path = req.uri().path();
    let require_oauth = req_path == "/mcp/oauth"
        || req
            .uri()
            .query()
            .is_some_and(|q| q.split('&').any(|kv| kv == "oauth=1"));
    let resource_meta_path = if req_path == "/mcp/oauth" {
        "/.well-known/oauth-protected-resource/mcp/oauth"
    } else {
        "/.well-known/oauth-protected-resource"
    };
    let www_auth = format!(
        r#"Bearer resource_metadata="{}{}""#,
        state.env.public_base_url, resource_meta_path
    );
    let unauthorized = |message: &str, rl: &RateLimitResult| {
        let mut resp = (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": message })),
        )
            .into_response();
        if let Ok(hv) = www_auth.parse() {
            resp.headers_mut().insert(header::WWW_AUTHENTICATE, hv);
        }
        attach_rl_headers(resp.headers_mut(), rl);
        resp
    };

    // Guests are limited by IP. A token is first charged to the IP's verification
    // bucket (refunded when valid), then to its account.
    let (principal, rl) = if auth_header.is_empty() {
        let rl = state.rate_limiter.check(&format!("ip:{ip}"), max, window);
        if !rl.allowed {
            return too_many_requests(&state, info, "public", &rl);
        }
        if require_oauth {
            return unauthorized("Unauthorized: OAuth Bearer token required", &rl);
        }
        (Principal::guest(), rl)
    } else {
        let ip_key = format!("auth:{ip}");
        let gate = state.rate_limiter.check(&ip_key, max, window);
        if !gate.allowed {
            return too_many_requests(&state, info, "public", &gate);
        }
        let Some(token) = auth_header.strip_prefix("Bearer ") else {
            return unauthorized("Unauthorized: Invalid Authorization header format", &gate);
        };
        let Some(principal) =
            resolve_bearer_principal(token.trim(), &state.env, state.db.as_ref()).await
        else {
            return unauthorized("Unauthorized: Invalid or revoked token", &gate);
        };
        let account = format!("acct:{}", principal.owner_id().unwrap_or_default());
        let rl = state.rate_limiter.check(&account, max, window);
        if !rl.allowed {
            // Not refunded: a flooding IP stops before the token lookup.
            return too_many_requests(&state, info, "bearer", &rl);
        }
        state.rate_limiter.refund(&ip_key, gate.reset_at_ms);
        (principal, rl)
    };

    let auth_mode = if principal.is_authenticated() {
        "bearer"
    } else {
        "public"
    };
    req.extensions_mut().insert(AuthExtension {
        principal,
        client_label: info.client.clone(),
    });

    let start = std::time::Instant::now();
    let mut resp = next.run(req).await;
    attach_rl_headers(resp.headers_mut(), &rl);
    let status = resp.status().as_u16();
    record_usage(
        &state,
        info,
        auth_mode,
        status,
        Some(start.elapsed().as_millis()),
    );

    resp
}

fn attach_rl_headers(
    headers: &mut axum::http::HeaderMap,
    rl: &RateLimitResult,
) {
    if let Ok(v) = rl.limit.to_string().parse() {
        headers.insert(HeaderName::from_static("x-ratelimit-limit"), v);
    }
    if let Ok(v) = rl.remaining.to_string().parse() {
        headers.insert(HeaderName::from_static("x-ratelimit-remaining"), v);
    }
    if let Ok(v) = rl.reset_at_ms.div_ceil(1000).to_string().parse() {
        headers.insert(HeaderName::from_static("x-ratelimit-reset"), v);
    }
}

async fn telegram_webhook(
    State(state): State<Arc<AppState>>,
    Path(path_secret): Path<String>,
    headers: axum::http::HeaderMap,
    Json(update): Json<TelegramUpdatePayload>,
) -> Response {
    let header_secret = headers
        .get("x-telegram-bot-api-secret-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if !timing_safe_equal_str(&path_secret, &state.env.telegram_webhook_secret)
        || !timing_safe_equal_str(header_secret, &state.env.telegram_webhook_secret)
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Unauthorized webhook request" })),
        )
            .into_response();
    }

    match handle_telegram_webhook_update(
        update,
        &state.env.telegram_allowed_chat_id,
        state.db.as_ref(),
    )
    .await
    {
        Ok(res) => Json(serde_json::json!({
            "ok": true,
            "accepted": res.accepted,
            "reason": res.reason,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("mcp-session-id"),
            HeaderName::from_static("mcp-protocol-version"),
        ])
        .expose_headers([
            HeaderName::from_static("mcp-session-id"),
            header::WWW_AUTHENTICATE,
            HeaderName::from_static("x-ratelimit-limit"),
            HeaderName::from_static("x-ratelimit-remaining"),
            HeaderName::from_static("x-ratelimit-reset"),
        ]);

    let mcp_routes = Router::new()
        .route(
            "/mcp",
            post(handle_mcp_post)
                .get(handle_mcp_get)
                .delete(handle_mcp_delete),
        )
        .route(
            "/mcp/oauth",
            post(handle_mcp_post)
                .get(handle_mcp_get)
                .delete(handle_mcp_delete),
        )
        .route("/sse", get(handle_sse_connect))
        .route("/messages", post(handle_sse_message))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            mcp_guard_middleware,
        ));

    Router::new()
        .route("/", get(home_handler))
        .route("/id", get(home_id_handler))
        .route("/robots.txt", get(robots_handler))
        .route("/sitemap.xml", get(sitemap_handler))
        .route("/og.png", get(og_png))
        .route("/privacy", get(privacy_handler))
        .route("/terms", get(terms_handler))
        .route("/health", get(health_handler))
        .route("/icon.png", get(icon_png))
        .route("/icon.svg", get(icon_svg))
        .route("/favicon.ico", get(favicon_ico))
        .route("/fonts/plus-jakarta-sans.woff2", get(font))
        .route("/apple-touch-icon.png", get(icon_png))
        .route("/webhook/telegram/{secret}", post(telegram_webhook))
        .merge(oauth_routes())
        .merge(dashboard_routes())
        .merge(mcp_routes)
        .layer(cors)
        .with_state(state)
}
