use std::collections::HashMap;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;
use std::task::{Context, Poll};

use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_core::Stream;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::mcp::server::{build_initialize_result, call_tool, list_tools_json};
use crate::principal::Principal;
use crate::services::sessions::{MAX_SESSION_ID_LEN, SSE_QUEUE_CAPACITY, StreamPermit};
use crate::state::{AppState, McpSession, SseSession};

#[derive(Debug, Clone)]
pub struct AuthExtension {
    pub principal: Principal,
    pub client_label: String,
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "error": { "code": code, "message": message.into() },
        "id": id,
    })
}

/// The trimmed `mcp-session-id` header, refused when longer than the limit.
fn session_header(headers: &HeaderMap) -> Result<Option<&str>, Box<Response>> {
    let sid = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if sid.is_some_and(|s| s.len() > MAX_SESSION_ID_LEN) {
        return Err(Box::new(session_error(
            StatusCode::BAD_REQUEST,
            "Bad Request: mcp-session-id is too long",
        )));
    }
    Ok(sid)
}

fn session_error(status: StatusCode, message: &str) -> Response {
    (status, Json(jsonrpc_error(Value::Null, -32000, message))).into_response()
}

fn busy(message: &str) -> Response {
    session_error(StatusCode::SERVICE_UNAVAILABLE, message)
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "result": result,
        "id": id,
    })
}

async fn process_jsonrpc_message(
    state: &AppState,
    session: &McpSession,
    msg: &Value,
) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();

    // Notifications (no id) do not get a JSON-RPC response
    let Some(req_id) = id else {
        return None;
    };

    if method.is_empty() {
        return Some(jsonrpc_error(req_id, -32600, "Invalid Request: missing method"));
    }

    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    let resp = match method {
        "initialize" => {
            let client_proto = params.get("protocolVersion").and_then(|v| v.as_str());
            jsonrpc_result(req_id, build_initialize_result(state, client_proto))
        }
        "ping" => jsonrpc_result(req_id, json!({})),
        "tools/list" => {
            let tools = list_tools_json(state, &session.principal).await;
            jsonrpc_result(req_id, json!({ "tools": tools }))
        }
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let parsed_args = match args {
                Value::String(s) => serde_json::from_str(&s).unwrap_or_else(|_| json!({})),
                other => other,
            };
            let start = std::time::Instant::now();
            let call_res = call_tool(state, &session.principal, name, &parsed_args).await;
            let elapsed_ms = start.elapsed().as_millis();
            let (status_code, detail) = match &call_res {
                Ok(r) if r.is_error == Some(true) => (400, format!("tool:{name} (err)")),
                Ok(_) => (200, format!("tool:{name}")),
                Err(_) => (404, format!("tool:{name} (denied)")),
            };
            state.usage.record(crate::services::public_catalog::UsageLogEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                method: "MCP tools/call".to_string(),
                client: session.client_label.clone(),
                auth_mode: if session.principal.is_authenticated() {
                    "bearer".to_string()
                } else {
                    "public".to_string()
                },
                ip_hash: "-".to_string(),
                status_code,
                detail: Some(detail),
                duration_ms: Some(elapsed_ms),
            });

            match call_res {
                Ok(result) => jsonrpc_result(
                    req_id,
                    serde_json::to_value(result).unwrap_or_else(|_| json!({})),
                ),
                Err((code, msg)) => jsonrpc_error(req_id, code, msg),
            }
        }
        _ => jsonrpc_error(req_id, -32601, format!("Method not found: {method}")),
    };

    Some(resp)
}

pub async fn handle_mcp_post(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthExtension>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(jsonrpc_error(Value::Null, -32700, "Parse error: Invalid JSON")),
        )
            .into_response();
    };

    let incoming_sid = match session_header(&headers) {
        Ok(sid) => sid.map(String::from),
        Err(resp) => return *resp,
    };

    let is_init = match &payload {
        Value::Object(obj) => obj.get("method").and_then(|v| v.as_str()) == Some("initialize"),
        Value::Array(arr) => arr
            .iter()
            .any(|v| v.get("method").and_then(|m| m.as_str()) == Some("initialize")),
        _ => false,
    };

    let session_id = match incoming_sid {
        Some(sid) => sid,
        None if is_init => Uuid::new_v4().to_string(),
        None => {
            return session_error(
                StatusCode::BAD_REQUEST,
                "Bad Request: No valid session ID provided",
            );
        }
    };

    // Sesi tidak pernah meminjamkan identitas: selalu pakai token request ini.
    // Sesi yang tidak dikenal atau kedaluwarsa dipulihkan secara transparan.
    let session = {
        let mut guard = state.mcp_sessions.write().await;
        let client_label = guard
            .get(&session_id)
            .map(|s| s.client_label.clone())
            .unwrap_or(auth.client_label);
        let session = McpSession {
            principal: auth.principal,
            client_label,
        };
        guard.touch(&session_id, session.clone(), Instant::now());
        session
    };

    let mut resp_headers = HeaderMap::new();
    if let Ok(hv) = session_id.parse() {
        resp_headers.insert("mcp-session-id", hv);
    }

    match payload {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in items {
                if let Some(r) = process_jsonrpc_message(&state, &session, &item).await {
                    responses.push(r);
                }
            }
            if responses.is_empty() {
                (StatusCode::ACCEPTED, resp_headers).into_response()
            } else {
                (StatusCode::OK, resp_headers, Json(Value::Array(responses))).into_response()
            }
        }
        other => match process_jsonrpc_message(&state, &session, &other).await {
            Some(r) => (StatusCode::OK, resp_headers, Json(r)).into_response(),
            None => (StatusCode::ACCEPTED, resp_headers).into_response(),
        },
    }
}

pub async fn handle_mcp_get(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthExtension>,
    headers: HeaderMap,
) -> Response {
    let sid = match session_header(&headers) {
        Ok(Some(sid)) => sid,
        Ok(None) => {
            return session_error(
                StatusCode::BAD_REQUEST,
                "Bad Request: Invalid or missing mcp-session-id header",
            );
        }
        Err(resp) => return *resp,
    };
    let Some(permit) = state.streams.acquire(&auth.principal) else {
        return busy("Too many open streams");
    };

    let session = McpSession {
        principal: auth.principal,
        client_label: auth.client_label,
    };
    state
        .mcp_sessions
        .write()
        .await
        .touch(sid, session, Instant::now());

    Sse::new(EmptySseStream { _permit: permit })
        .keep_alive(KeepAlive::default())
        .into_response()
}

pub async fn handle_mcp_delete(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthExtension>,
    headers: HeaderMap,
) -> Response {
    let sid = match session_header(&headers) {
        Ok(Some(sid)) => sid,
        Ok(None) => {
            return session_error(
                StatusCode::BAD_REQUEST,
                "Bad Request: Invalid or missing mcp-session-id header",
            );
        }
        Err(resp) => return *resp,
    };

    let mut guard = state.mcp_sessions.write().await;
    // A session may be closed by its creator; guest sessions by anyone holding the ID.
    let allowed = guard
        .get(sid)
        .is_some_and(|s| !s.principal.is_authenticated() || s.principal == auth.principal);
    if allowed && guard.remove(sid) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(jsonrpc_error(
                Value::Null,
                -32000,
                "Session not found or expired",
            )),
        )
            .into_response()
    }
}

pub async fn handle_sse_connect(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthExtension>,
) -> Response {
    let Some(permit) = state.streams.acquire(&auth.principal) else {
        return busy("Too many open streams");
    };
    let session_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel::<String>(SSE_QUEUE_CAPACITY);

    {
        let mut guard = state.sse_sessions.write().await;
        guard.insert(
            session_id.clone(),
            SseSession {
                principal: auth.principal,
                client_label: auth.client_label,
                tx: tx.clone(),
            },
        );
    }

    let endpoint_event = format!("/messages?sessionId={session_id}");
    let _ = tx.try_send(format!("endpoint::{endpoint_event}"));

    let stream = SseReceiverStream {
        rx,
        state,
        session_id,
        _permit: permit,
    };

    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

struct SseReceiverStream {
    rx: mpsc::Receiver<String>,
    state: Arc<AppState>,
    session_id: String,
    _permit: StreamPermit,
}

impl Drop for SseReceiverStream {
    fn drop(&mut self) {
        let state = self.state.clone();
        let sid = self.session_id.clone();
        tokio::spawn(async move {
            let mut guard = state.sse_sessions.write().await;
            guard.remove(&sid);
        });
    }
}

impl Stream for SseReceiverStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(msg)) => {
                let ev = if let Some(ep) = msg.strip_prefix("endpoint::") {
                    Event::default().event("endpoint").data(ep)
                } else {
                    Event::default().event("message").data(msg)
                };
                Poll::Ready(Some(Ok(ev)))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

pub async fn handle_sse_message(
    State(state): State<Arc<AppState>>,
    Extension(auth): Extension<AuthExtension>,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let Some(session_id) = q.get("sessionId").map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid or missing sessionId query parameter" })),
        )
            .into_response();
    };

    let (session, tx) = {
        let guard = state.sse_sessions.read().await;
        let Some(s) = guard.get(session_id) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Invalid or missing sessionId query parameter" })),
            )
                .into_response();
        };
        // Responses go to the stream owner, so only that principal may post.
        if s.principal != auth.principal {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "Token does not match this SSE session" })),
            )
                .into_response();
        }
        (
            McpSession {
                principal: auth.principal,
                client_label: s.client_label.clone(),
            },
            s.tx.clone(),
        )
    };

    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid JSON body" })),
        )
            .into_response();
    };

    // Reserve the reply slot first, so a tool never runs when it cannot answer.
    let slot = if payload.get("id").is_some() {
        match tx.try_reserve() {
            Ok(slot) => Some(slot),
            Err(_) => return busy("Stream queue is full"),
        }
    } else {
        None
    };
    if let Some(resp) = process_jsonrpc_message(&state, &session, &payload).await
        && let Some(slot) = slot
    {
        slot.send(resp.to_string());
    }

    (StatusCode::ACCEPTED, "Accepted").into_response()
}

pub async fn close_all_mcp_sessions(state: &AppState) {
    state.mcp_sessions.write().await.clear();
    state.sse_sessions.write().await.clear();
}

struct EmptySseStream {
    _permit: StreamPermit,
}

impl Stream for EmptySseStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Pending
    }
}
