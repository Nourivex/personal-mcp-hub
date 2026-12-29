//! The real SupabaseDb requests, captured by a local server.
//! The service role bypasses RLS, so these filters are the security boundary.
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, Uri};
use serde_json::{Value, json};

use personal_mcp_hub::services::db::{DatabaseBackend, NewSentNewsItem, SupabaseDb};

type Seen = Arc<Mutex<Vec<(Method, Uri, Value)>>>;

async fn record(
    State(seen): State<Seen>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> axum::Json<Value> {
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let row = json!([{"id": 1, "slug": "s", "version": 1, "title": "t",
        "markdown_content": "m", "created_at": "now"}]);
    let reply = if method == Method::POST {
        row
    } else {
        json!([])
    };
    seen.lock().unwrap().push((method, uri, body));
    axum::Json(reply)
}

fn query(uri: &Uri) -> Vec<(String, String)> {
    url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .into_owned()
        .collect()
}

fn values(uri: &Uri, key: &str) -> Vec<String> {
    query(uri)
        .into_iter()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v)
        .collect()
}

#[tokio::test]
async fn every_blueprint_and_news_request_is_scoped_to_its_owner() {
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
    let expected = vec![format!("eq.{owner}")];

    db.get_next_blueprint_version(owner, "s").await.unwrap();
    db.list_project_blueprints(owner, None, 5).await.unwrap();
    db.list_project_blueprints(owner, Some("s"), 5)
        .await
        .unwrap();
    db.get_project_blueprint(owner, "s", None).await.unwrap();
    db.get_project_blueprint(owner, "s", Some(2)).await.unwrap();
    db.query_news_history(owner, 7, None).await.unwrap();
    db.query_news_history(owner, 7, Some("x),owner_id.eq.owner"))
        .await
        .unwrap();
    db.insert_project_blueprint(owner, "s", 1, "t", "m")
        .await
        .unwrap();
    db.insert_sent_news(
        owner,
        vec![NewSentNewsItem {
            url: "https://e.com".into(),
            title: "t".into(),
            category: None,
        }],
    )
    .await
    .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 9);
    for (method, uri, _) in seen.iter().filter(|(m, _, _)| *m == Method::GET) {
        assert_eq!(values(uri, "owner_id"), expected, "{method} {uri}");
    }
    let (_, uri, body) = &seen[7];
    assert_eq!(uri.path(), "/rest/v1/mcp_project_blueprints");
    assert_eq!(body["owner_id"], owner);
    let (_, uri, body) = &seen[8];
    assert_eq!(uri.path(), "/rest/v1/mcp_sent_news_history");
    assert_eq!(values(uri, "on_conflict"), vec!["owner_id,url_hash"]);
    assert_eq!(body[0]["owner_id"], owner);
}
