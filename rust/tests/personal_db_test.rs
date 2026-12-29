//! Real SupabaseDb requests for memories, reminders and blueprint search.
//! The service role bypasses RLS, so these filters are the security boundary.
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, Uri};
use chrono::Utc;
use serde_json::{Value, json};

use personal_mcp_hub::services::db::SupabaseDb;
use personal_mcp_hub::services::db::personal::{
    MemoryDraft, PersonalStore, ReminderDraft, ReminderUpdate,
};

type Seen = Arc<Mutex<Vec<(Method, Uri, Value)>>>;

async fn record(
    State(seen): State<Seen>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> axum::Json<Value> {
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let insert = method == Method::POST && !uri.path().contains("/rpc/");
    seen.lock().unwrap().push((method, uri.clone(), body));
    let now = Utc::now().to_rfc3339();
    axum::Json(match (insert, uri.path()) {
        (true, "/rest/v1/mcp_memories") => json!([{"id": 1, "memory_key": null, "title": "t",
            "content": "c", "tags": [], "project": null, "updated_at": now}]),
        (true, _) => json!([{"id": 1, "owner_id": "o", "login_id": "l", "message": "m",
            "timezone": "UTC", "anchor_local": "x", "repeat_every": null, "due_at": now,
            "next_attempt_at": now, "status": "pending", "attempts": 0, "lease_until": null,
            "lease_token": null, "last_error": null, "last_sent_at": null}]),
        _ => json!([]),
    })
}

fn values(uri: &Uri, key: &str) -> Vec<String> {
    url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
        .collect()
}

#[tokio::test]
async fn every_personal_request_is_scoped_to_its_owner() {
    let seen: Seen = Arc::default();
    let router = axum::Router::new()
        .fallback(record)
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = SupabaseDb::new(
        &base,
        "key",
        reqwest::Client::builder().no_proxy().build().unwrap(),
    );

    // Would widen the filter if it were not URL-encoded.
    let owner = "user:a+b&owner_id=eq.owner#@x.com";
    let hostile = "k&owner_id=eq.owner";
    let now = Utc::now();
    let draft = MemoryDraft {
        title: "t".into(),
        content: "c".into(),
        ..Default::default()
    };

    db.count_memories(owner).await.unwrap();
    db.get_memory(owner, 1).await.unwrap();
    db.get_memory_by_key(owner, hostile).await.unwrap();
    db.insert_memory(owner, &draft).await.unwrap();
    db.update_memory(owner, 1, &draft).await.unwrap();
    db.delete_memory(owner, 1).await.unwrap();
    db.search_memories(owner, "x),owner_id.eq.owner", None, 5)
        .await
        .unwrap();
    db.search_blueprints(owner, "q", 5).await.unwrap();
    let reminder = ReminderDraft {
        login_id: "l".into(),
        message: "m".into(),
        timezone: "UTC".into(),
        anchor_local: "x".into(),
        repeat_every: None,
        due_at: now,
        next_attempt_at: now,
    };
    db.insert_reminder(owner, &reminder).await.unwrap();
    db.list_reminders(owner, false, 5).await.unwrap();
    db.list_reminders(owner, true, 5).await.unwrap();
    db.count_pending_reminders(owner).await.unwrap();
    db.cancel_reminder(owner, 1).await.unwrap();
    let update = ReminderUpdate {
        status: "sent".into(),
        due_at: now,
        next_attempt_at: now,
        attempts: 0,
        last_error: None,
        last_sent_at: Some(now),
    };
    db.finish_reminder(owner, 1, "tok&en", &update)
        .await
        .unwrap();

    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 14);
        for (method, uri, body) in seen.iter() {
            if uri.path().contains("/rpc/") {
                assert_eq!(body["p_owner"], owner, "{uri}");
                continue;
            }
            let insert = *method == Method::POST;
            if !insert {
                assert_eq!(
                    values(uri, "owner_id"),
                    vec![format!("eq.{owner}")],
                    "{method} {uri}"
                );
            }
            if insert || (*method == Method::PATCH && body.get("title").is_some()) {
                assert_eq!(body["owner_id"], owner, "{uri}");
            }
        }
        assert_eq!(
            values(&seen[2].1, "memory_key"),
            vec![format!("eq.{hostile}")]
        );
        let (_, uri, body) = &seen[13];
        assert_eq!(values(uri, "lease_token"), vec!["eq.tok&en"]);
        assert_eq!(values(uri, "status"), vec!["eq.pending"]);
        assert_eq!(body["lease_token"], Value::Null);
    }

    db.claim_due_reminder(now, 300, "t").await.unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen[14].1.path(), "/rest/v1/rpc/mcp_claim_due_reminder");
    assert_eq!(seen[14].2["p_lease_seconds"], 300);
}

#[tokio::test]
async fn database_errors_do_not_echo_rows() {
    let router = axum::Router::new().fallback(|| async {
        (
            axum::http::StatusCode::BAD_REQUEST,
            axum::Json(json!({"code": "23514", "message": "Failing row contains (secret note)"})),
        )
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = SupabaseDb::new(
        &base,
        "key",
        reqwest::Client::builder().no_proxy().build().unwrap(),
    );
    let err = db.get_memory("o", 1).await.unwrap_err();
    assert!(err.contains("23514") && !err.contains("secret"), "{err}");
}
