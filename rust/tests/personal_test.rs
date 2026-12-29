//! Personal tools, reminder delivery and developer integrations.
//! Every "external" API is a server on 127.0.0.1.
mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode, Uri, header};
use axum::response::IntoResponse;
use base64::{
    Engine as _, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use tower::ServiceExt;

use common::{MockDb, connect, read_body_str, test_env};
use personal_mcp_hub::app::build_router;
use personal_mcp_hub::dashboard::google_login_session;
use personal_mcp_hub::mcp::server::{call_tool, list_tools_json};
use personal_mcp_hub::principal::{OWNER_VAULT_ID, OwnerMarker, Principal};
use personal_mcp_hub::services::db::personal::{PersonalStore, ReminderDraft, ReminderRow};
use personal_mcp_hub::services::vault::{
    UserIntegrationConfig, load_vault, save_user_vault_config,
};
use personal_mcp_hub::state::AppState;
use personal_mcp_hub::tools::ToolCallResult;
use personal_mcp_hub::tools::personal::api::ApiBases;
use personal_mcp_hub::tools::personal::{call_with, connections, github, reminders, scheduler};

const ALICE: &str = "Alice@Example.com";
const BOB: &str = "bob@example.com";
const PHONE: &str = "phone@example.com";

struct Hub {
    app: axum::Router,
    state: Arc<AppState>,
    db: Arc<MockDb>,
}

fn hub() -> Hub {
    let mut env = test_env(10_000);
    env.owner_emails = vec![PHONE.to_string()];
    let db = Arc::new(MockDb::default());
    let mut state = AppState::new(env, db.clone(), PathBuf::from("../public"));
    Arc::get_mut(&mut state).unwrap().http = reqwest::Client::builder().no_proxy().build().unwrap();
    Hub {
        app: build_router(state.clone()),
        state,
        db,
    }
}

fn user(hub: &Hub, email: &str) -> Principal {
    Principal::resolve(email, None, &hub.state.env)
}

fn text(result: &ToolCallResult) -> &str {
    &result.content[0].text
}

fn parsed(result: &ToolCallResult) -> Value {
    assert_eq!(result.is_error, None, "{}", text(result));
    serde_json::from_str(text(result)).unwrap()
}

fn failed(result: &ToolCallResult) -> &str {
    assert_eq!(result.is_error, Some(true), "{}", text(result));
    text(result)
}

async fn run(hub: &Hub, who: &Principal, name: &str, args: Value) -> ToolCallResult {
    call_tool(&hub.state, who, name, &args).await.unwrap()
}

// ---------- mock HTTP ----------

#[derive(Clone)]
struct Hit {
    method: Method,
    uri: String,
    headers: HeaderMap,
    body: Value,
}

type Route = Box<dyn Fn(&str) -> (u16, Value) + Send + Sync>;

#[derive(Clone)]
struct Mock {
    hits: Arc<Mutex<Vec<Hit>>>,
    route: Arc<Route>,
}

async fn answer(
    State(mock): State<Mock>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let uri = uri.to_string();
    let (status, reply) = (mock.route)(&uri);
    mock.hits.lock().unwrap().push(Hit {
        method,
        uri,
        headers,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    });
    (StatusCode::from_u16(status).unwrap(), axum::Json(reply))
}

async fn mock(
    route: impl Fn(&str) -> (u16, Value) + Send + Sync + 'static,
) -> (ApiBases, Arc<Mutex<Vec<Hit>>>) {
    let state = Mock {
        hits: Arc::default(),
        route: Arc::new(Box::new(route)),
    };
    let hits = state.hits.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = axum::Router::new().fallback(answer).with_state(state);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (ApiBases::for_local_tests(addr), hits)
}

async fn api(
    bases: &ApiBases,
    hub: &Hub,
    who: &Principal,
    name: &str,
    args: Value,
) -> ToolCallResult {
    call_with(bases, &hub.state, who, name, &args)
        .await
        .unwrap()
}

// ---------- listing ----------

#[tokio::test]
async fn personal_tools_follow_login_and_integrations() {
    let hub = hub();
    let names = |who: Principal| {
        let state = hub.state.clone();
        async move {
            list_tools_json(&state, &who)
                .await
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        }
    };
    let gated = [
        "create_reminder",
        "github_read_file",
        "get_deploy_status",
        "list_trello_cards",
    ];
    let before = names(user(&hub, ALICE)).await;
    assert!(before.iter().any(|n| n == "save_memory"));
    assert!(before.iter().any(|n| n == "search_blueprints"));
    assert!(!gated.iter().any(|g| before.iter().any(|n| n == g)));
    let guest = names(Principal::guest()).await;
    assert!(!guest.iter().any(|n| n == "save_memory"));
    assert!(
        call_tool(&hub.state, &Principal::guest(), "save_memory", &json!({}))
            .await
            .is_err()
    );

    connect(&hub.db, ALICE, &hub.state.env).await;
    let after = names(user(&hub, ALICE)).await;
    assert!(gated.iter().all(|g| after.iter().any(|n| n == g)));
    // Bob stays without them.
    assert!(
        !names(user(&hub, BOB))
            .await
            .iter()
            .any(|n| n == "create_reminder")
    );
    let refused = run(&hub, &user(&hub, BOB), "get_deploy_status", json!({})).await;
    assert!(failed(&refused).contains("Vercel belum terhubung"));
}

// ---------- memory ----------

#[tokio::test]
async fn memories_belong_to_one_account() {
    let hub = hub();
    let alice = user(&hub, ALICE);
    // Same account through another client.
    let alice_again = user(&hub, "alice@example.com");
    let bob = user(&hub, BOB);

    let saved = parsed(
        &run(
            &hub,
            &alice,
            "save_memory",
            json!({"title": "Stack", "content": "Rust", "tags": ["db"]}),
        )
        .await,
    );
    let id = saved["id"].as_i64().unwrap();
    let seen = parsed(
        &run(
            &hub,
            &alice_again,
            "search_memory",
            json!({"query": "rust"}),
        )
        .await,
    );
    assert_eq!(seen["count"], 1);
    assert_eq!(
        parsed(&run(&hub, &bob, "search_memory", json!({})).await)["count"],
        0
    );
    assert_eq!(
        parsed(&run(&hub, &bob, "search_memory", json!({"id": id})).await)["count"],
        0
    );
    failed(&run(&hub, &bob, "save_memory", json!({"id": id, "title": "x"})).await);
    failed(&run(&hub, &bob, "delete_memory", json!({"id": id})).await);
    parsed(&run(&hub, &alice, "delete_memory", json!({"id": id})).await);
}

#[tokio::test]
async fn memory_updates_never_overwrite_something_else() {
    let hub = hub();
    let alice = user(&hub, ALICE);
    let save = |args: Value| run(&hub, &alice, "save_memory", args);

    let first = parsed(&save(json!({"key": "a", "title": "A", "content": "one"})).await);
    assert_eq!(first["action"], "created");
    let again = parsed(&save(json!({"key": "a", "content": "two"})).await);
    assert_eq!(again["action"], "updated");
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["previous_title"], "A");
    let b = parsed(&save(json!({"key": "b", "title": "B", "content": "b"})).await);
    let conflict = save(json!({"id": b["id"], "key": "a", "title": "hijack"})).await;
    assert!(failed(&conflict).contains("key"));
    let full = parsed(&run(&hub, &alice, "search_memory", json!({"key": "a"})).await);
    assert_eq!(full["items"][0]["title"], "A");
    assert_eq!(full["items"][0]["content"], "two");

    failed(&save(json!({"title": "no content"})).await);
    failed(&save(json!({"title": "t", "content": "x".repeat(10_001)})).await);
    failed(
        &save(json!({"title": "t", "content": "c", "tags": vec!["t"; 1]
        .into_iter().chain(["1","2","3","4","5","6","7","8","9","10"]).collect::<Vec<_>>()}))
        .await,
    );
}

#[tokio::test]
async fn memory_quota_is_per_account() {
    let hub = hub();
    let alice = user(&hub, ALICE);
    let draft = personal_mcp_hub::services::db::personal::MemoryDraft {
        title: "t".into(),
        content: "c".into(),
        ..Default::default()
    };
    for _ in 0..500 {
        hub.db
            .insert_memory(alice.owner_id().unwrap(), &draft)
            .await
            .unwrap();
    }
    let full = run(
        &hub,
        &alice,
        "save_memory",
        json!({"title": "t", "content": "c"}),
    )
    .await;
    assert!(failed(&full).contains("Kuota"));
    parsed(
        &run(
            &hub,
            &user(&hub, BOB),
            "save_memory",
            json!({"title": "t", "content": "c"}),
        )
        .await,
    );
}

#[tokio::test]
async fn blueprint_search_uses_the_callers_owner() {
    let hub = hub();
    parsed(
        &run(
            &hub,
            &user(&hub, ALICE),
            "search_blueprints",
            json!({"query": "x", "owner_id": "owner"}),
        )
        .await,
    );
    failed(&run(&hub, &user(&hub, ALICE), "search_blueprints", json!({})).await);
    let seen = hub.db.personal.blueprint_queries.lock().unwrap();
    assert_eq!(
        seen.as_slice(),
        [("user:alice@example.com".to_string(), "x".to_string())]
    );
}

// ---------- time rules ----------

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().to_utc()
}

#[test]
fn when_accepts_offsets_and_local_time() {
    let jakarta = chrono_tz::Asia::Jakarta;
    assert_eq!(
        reminders::parse_when("2030-01-31T09:00:00+09:00", jakarta).unwrap(),
        utc("2030-01-31T00:00:00Z")
    );
    assert_eq!(
        reminders::parse_when("2030-01-31 09:00", jakarta).unwrap(),
        utc("2030-01-31T02:00:00Z")
    );
    let ny = chrono_tz::America::New_York;
    assert!(
        reminders::parse_when("2030-03-10 02:30", ny)
            .unwrap_err()
            .contains("DST")
    );
    // Repeated hour: the first one.
    assert_eq!(
        reminders::parse_when("2030-11-03T01:30", ny).unwrap(),
        utc("2030-11-03T05:30:00Z")
    );
    assert!(reminders::parse_when("besok pagi", jakarta).is_err());
}

fn repeating(anchor: &str, tz: &str, due: &str, every: &str) -> ReminderRow {
    ReminderRow {
        id: 1,
        owner_id: "o".into(),
        login_id: "l".into(),
        message: "m".into(),
        timezone: tz.into(),
        anchor_local: anchor.into(),
        repeat_every: Some(every.into()),
        due_at: utc(due),
        next_attempt_at: utc(due),
        status: "pending".into(),
        attempts: 0,
        lease_until: None,
        lease_token: None,
        last_error: None,
        last_sent_at: None,
    }
}

#[test]
fn repeats_keep_the_wall_clock_and_collapse_missed_runs() {
    let ny = "America/New_York";
    let row = repeating("2030-03-09T02:30:00", ny, "2030-03-09T07:30:00Z", "daily");
    // The gap day moves forward, the day after is back at 02:30.
    let gap = reminders::next_occurrence(&row, utc("2030-03-09T07:30:00Z")).unwrap();
    assert_eq!(gap, utc("2030-03-10T07:30:00Z"));
    let mut moved = row.clone();
    moved.due_at = gap;
    assert_eq!(
        reminders::next_occurrence(&moved, gap).unwrap(),
        utc("2030-03-11T06:30:00Z")
    );
    // Ten days offline: one next run, in the future.
    assert_eq!(
        reminders::next_occurrence(&row, utc("2030-03-19T12:00:00Z")).unwrap(),
        utc("2030-03-20T06:30:00Z")
    );
    let weekly = repeating(
        "2030-01-07T09:00:00",
        "Asia/Jakarta",
        "2030-01-07T02:00:00Z",
        "weekly",
    );
    assert_eq!(
        reminders::next_occurrence(&weekly, utc("2030-01-07T02:00:30Z")).unwrap(),
        utc("2030-01-14T02:00:00Z")
    );
}

#[tokio::test]
async fn reminder_creation_is_validated_and_private() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    connect(&hub.db, BOB, &hub.state.env).await;
    let alice = user(&hub, ALICE);
    let create = |args: Value| run(&hub, &alice, "create_reminder", args);
    let soon = (Utc::now() + Duration::hours(1)).to_rfc3339();

    assert!(
        failed(&create(json!({"message": "m", "when": "2020-01-01 09:00"})).await)
            .contains("lewat")
    );
    let far = (Utc::now() + Duration::days(400)).to_rfc3339();
    failed(&create(json!({"message": "m", "when": far})).await);
    failed(&create(json!({"message": "m", "when": soon, "timezone": "Mars/Base"})).await);
    failed(&create(json!({"message": "m", "when": soon, "repeat": "hourly"})).await);

    let made = parsed(&create(json!({"message": "m", "when": soon})).await);
    assert_eq!(made["timezone"], "Asia/Jakarta");
    let bob = user(&hub, BOB);
    assert_eq!(
        parsed(&run(&hub, &bob, "list_reminders", json!({})).await)["count"],
        0
    );
    failed(&run(&hub, &bob, "cancel_reminder", json!({"id": made["id"]})).await);
    parsed(&run(&hub, &alice, "cancel_reminder", json!({"id": made["id"]})).await);

    for _ in 0..50 {
        parsed(&create(json!({"message": "m", "when": soon})).await);
    }
    assert!(failed(&create(json!({"message": "m", "when": soon})).await).contains("Batas"));
}

// ---------- scheduler ----------

async fn remind(hub: &Hub, who: &Principal, login: &str, repeat: Option<&str>) -> i64 {
    let due = Utc::now() - Duration::hours(2);
    let draft = ReminderDraft {
        login_id: login.to_string(),
        message: "minum <air>".into(),
        timezone: "Asia/Jakarta".into(),
        anchor_local: due
            .with_timezone(&chrono_tz::Asia::Jakarta)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
        repeat_every: repeat.map(String::from),
        due_at: due,
        next_attempt_at: due,
    };
    hub.db
        .insert_reminder(who.owner_id().unwrap(), &draft)
        .await
        .unwrap()
        .id
}

fn stored(hub: &Hub, id: i64) -> ReminderRow {
    let rows = hub.db.personal.reminders.lock().unwrap();
    rows.iter().find(|r| r.id == id).cloned().unwrap()
}

async fn tick(hub: &Hub, bases: &ApiBases, now: DateTime<Utc>) -> usize {
    let (_keep, shutdown) = tokio::sync::watch::channel(false);
    scheduler::tick(bases, &hub.state, now, &shutdown)
        .await
        .unwrap()
}

fn sent_ok(_: &str) -> (u16, Value) {
    (200, json!({"ok": true, "result": {"message_id": 1}}))
}

#[tokio::test]
async fn due_reminders_use_the_owners_own_bot_once() {
    let hub = hub();
    let (bases, hits) = mock(sent_ok).await;
    // The vault key keeps the login's case; owner_id is lower case.
    connect(&hub.db, ALICE, &hub.state.env).await;
    let alice = user(&hub, ALICE);
    let once = remind(&hub, &alice, ALICE, None).await;
    let daily = remind(&hub, &alice, ALICE, Some("daily")).await;

    let now = Utc::now();
    let (a, b) = tokio::join!(tick(&hub, &bases, now), tick(&hub, &bases, now));
    assert_eq!(a + b, 2);
    let hits = hits.lock().unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|h| h.uri == "/bot555:TEST_BOT/sendMessage"));
    assert_eq!(hits[0].body["chat_id"], "42");
    let message = hits[0].body["text"].as_str().unwrap();
    assert!(message.contains("minum &lt;air&gt;") && message.contains("terlambat"));
    assert_eq!(stored(&hub, once).status, "sent");
    let next = stored(&hub, daily);
    assert_eq!(next.status, "pending");
    assert!(next.due_at > now && next.due_at < now + Duration::days(1));
}

#[tokio::test]
async fn failures_back_off_then_give_up_and_never_use_the_hub_bot() {
    let hub = hub();
    let (bases, hits) = mock(|_| (500, json!({"ok": false}))).await;
    let alice = user(&hub, ALICE);
    let id = remind(&hub, &alice, ALICE, None).await;

    // Not connected: retried later, nothing sent.
    let now = Utc::now();
    assert_eq!(tick(&hub, &bases, now).await, 1);
    assert!(hits.lock().unwrap().is_empty());
    let row = stored(&hub, id);
    assert_eq!((row.attempts, row.status.as_str()), (1, "pending"));
    assert_eq!(row.next_attempt_at, now + Duration::minutes(1));
    assert_eq!(tick(&hub, &bases, now).await, 0);

    connect(&hub.db, ALICE, &hub.state.env).await;
    let mut at = row.next_attempt_at;
    for _ in 0..scheduler::BACKOFF_MINUTES.len() {
        assert_eq!(tick(&hub, &bases, at).await, 1);
        at = stored(&hub, id).next_attempt_at;
    }
    assert_eq!(stored(&hub, id).status, "failed");
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .all(|h| h.uri.starts_with("/bot555:TEST_BOT/"))
    );
}

#[tokio::test]
async fn rejected_tokens_fail_at_once_and_retry_after_is_honoured() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let alice = user(&hub, ALICE);
    let (blocked, _) = mock(|_| (403, json!({"ok": false, "description": "blocked"}))).await;
    let id = remind(&hub, &alice, ALICE, None).await;
    tick(&hub, &blocked, Utc::now()).await;
    let row = stored(&hub, id);
    assert_eq!(row.status, "failed");
    assert!(!row.last_error.unwrap().contains("555:"));

    let (limited, _) = mock(|_| {
        (
            429,
            json!({"ok": false, "parameters": {"retry_after": 600}}),
        )
    })
    .await;
    let id = remind(&hub, &alice, ALICE, None).await;
    let now = Utc::now();
    tick(&hub, &limited, now).await;
    assert_eq!(
        stored(&hub, id).next_attempt_at,
        now + Duration::seconds(600)
    );
}

#[tokio::test]
async fn a_lease_hides_a_claim_until_it_expires() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, hits) = mock(sent_ok).await;
    let id = remind(&hub, &user(&hub, ALICE), ALICE, None).await;
    let now = Utc::now();
    // A process that claimed and then died.
    hub.db
        .claim_due_reminder(now, scheduler::LEASE_SECS, "dead")
        .await
        .unwrap();
    assert_eq!(tick(&hub, &bases, now).await, 0);
    assert_eq!(
        tick(
            &hub,
            &bases,
            now + Duration::seconds(scheduler::LEASE_SECS + 1)
        )
        .await,
        1
    );
    assert_eq!(hits.lock().unwrap().len(), 1);
    assert_eq!(stored(&hub, id).status, "sent");
}

#[tokio::test]
async fn owner_reminders_read_the_shared_vault_or_the_old_login_row() {
    let hub = hub();
    let owner = Principal::resolve(PHONE, Some(OwnerMarker::Email), &hub.state.env);
    // Created with the passkey, while only the old per-email row exists.
    let secret = Principal::resolve(
        "admin@mcp.nour.web.id",
        Some(OwnerMarker::Secret),
        &hub.state.env,
    );
    connect(&hub.db, PHONE, &hub.state.env).await;
    let (bases, hits) = mock(sent_ok).await;
    let id = remind(&hub, &secret, "admin@mcp.nour.web.id", None).await;
    tick(&hub, &bases, Utc::now()).await;
    assert_eq!(stored(&hub, id).status, "sent");
    assert_eq!(hits.lock().unwrap()[0].uri, "/bot555:TEST_BOT/sendMessage");

    let shared = UserIntegrationConfig {
        telegram_bot_token: Some("9:SHARED".into()),
        telegram_chat_id: Some("7".into()),
        ..Default::default()
    };
    save_user_vault_config(hub.db.as_ref(), OWNER_VAULT_ID, &shared, &hub.state.env)
        .await
        .unwrap();
    remind(&hub, &owner, PHONE, None).await;
    tick(&hub, &bases, Utc::now()).await;
    assert_eq!(hits.lock().unwrap()[1].uri, "/bot9:SHARED/sendMessage");
}

#[tokio::test]
async fn an_account_cannot_borrow_another_vault() {
    let hub = hub();
    connect(&hub.db, BOB, &hub.state.env).await;
    connect(&hub.db, OWNER_VAULT_ID, &hub.state.env).await;
    let (bases, hits) = mock(sent_ok).await;
    let alice = user(&hub, ALICE);
    let a = remind(&hub, &alice, BOB, None).await;
    let b = remind(&hub, &alice, OWNER_VAULT_ID, None).await;
    tick(&hub, &bases, Utc::now()).await;
    assert!(hits.lock().unwrap().is_empty());
    assert_eq!(stored(&hub, a).status, "failed");
    assert_eq!(stored(&hub, b).status, "failed");
}

#[tokio::test]
async fn scheduler_survives_missing_tables_and_stops_on_shutdown() {
    let hub = hub();
    hub.db.personal.missing_tables.store(true, Ordering::SeqCst);
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(scheduler::run(hub.state.clone(), stopped));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!task.is_finished());
    stop.send(true).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), task)
        .await
        .expect("scheduler did not stop")
        .unwrap();
}

// ---------- GitHub ----------

#[tokio::test]
async fn github_paths_cannot_leave_the_repository() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, hits) = mock(|_| (200, json!([]))).await;
    let alice = user(&hub, ALICE);
    for args in [
        json!({"repo": "o/.."}),
        json!({"repo": "o/r/../../user"}),
        json!({"repo": "o/r", "path": "../../../user"}),
        json!({"repo": "o/r", "path": "a/./b"}),
        json!({"repo": "o/r", "path": "a\\..\\b"}),
        json!({"repo": "o/r", "ref": "../x"}),
    ] {
        let res = api(&bases, &hub, &alice, "github_read_file", args.clone()).await;
        if res.is_error.is_none() {
            // Anything accepted must still be inside this repo's contents.
            let last = hits.lock().unwrap().last().unwrap().uri.clone();
            assert!(last.starts_with("/repos/o/r/contents"), "{args} {last}");
        }
    }
    api(
        &bases,
        &hub,
        &alice,
        "github_read_file",
        json!({"repo": "o/r", "path": "%2e%2e/a?b#c", "ref": "a&b"}),
    )
    .await;
    let last = hits.lock().unwrap().last().unwrap().uri.clone();
    assert_eq!(last, "/repos/o/r/contents/%252e%252e/a%3Fb%23c?ref=a%26b");
}

#[tokio::test]
async fn github_reads_bounded_text_only() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let file = |bytes: &[u8], size: u64| {
        json!({"type": "file", "path": "f", "size": size, "encoding": "base64",
            "content": STANDARD.encode(bytes)})
    };
    let (bases, hits) = mock(move |uri| {
        let reply = if uri.ends_with("/text") {
            file(b"halo dunia", 10)
        } else if uri.ends_with("/bin") {
            file(&[0, 159, 1], 3)
        } else {
            file(b"", 10_000_000)
        };
        (200, reply)
    })
    .await;
    let alice = user(&hub, ALICE);
    let read = |path: &str, max: u64| {
        let args = json!({"repo": "o/r", "path": path, "max_chars": max});
        api(&bases, &hub, &alice, "github_read_file", args)
    };
    let text = parsed(&read("text", 4).await);
    assert_eq!(text["content"], "halo...");
    assert_eq!(text["truncated"], true);
    assert!(failed(&read("bin", 100).await).contains("biner"));
    assert!(failed(&read("big", 100).await).contains("besar"));
    let auth = hits.lock().unwrap()[0].headers["authorization"].clone();
    assert_eq!(auth, "Bearer gh_TEST");
}

#[tokio::test]
async fn github_activity_degrades_per_section() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, _) = mock(|uri| {
        if uri.contains("/actions/") {
            (403, json!({"message": "Resource not accessible"}))
        } else if uri.contains("/issues") {
            (
                200,
                json!([{"number": 1, "title": "bug"}, {"number": 2, "pull_request": {}}]),
            )
        } else {
            (200, json!([]))
        }
    })
    .await;
    let out = parsed(
        &api(
            &bases,
            &hub,
            &user(&hub, ALICE),
            "github_list_activity",
            json!({"repo": "o/r"}),
        )
        .await,
    );
    assert_eq!(out["issues"].as_array().unwrap().len(), 1);
    assert!(
        out["actions_runs"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("403")
    );
}

#[tokio::test]
async fn github_issue_is_one_quiet_request() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, hits) = mock(|_| (500, json!({"message": "boom"}))).await;
    let args = json!({"repo": "o/r", "title": "hi @someone", "body": "@org/team a@b.com"});
    failed(
        &api(
            &bases,
            &hub,
            &user(&hub, ALICE),
            "github_create_issue",
            args,
        )
        .await,
    );
    let hits = hits.lock().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, Method::POST);
    assert_eq!(hits[0].body["title"], "hi @\u{200B}someone");
    assert_eq!(hits[0].body["body"], "@\u{200B}org/team a@b.com");
    assert_eq!(github::defuse_mentions("(@x)"), "(@\u{200B}x)");
}

// ---------- Vercel and Trello ----------

#[tokio::test]
async fn deploy_status_shows_a_bounded_error_tail_without_the_token() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, hits) = mock(|uri| {
        if uri.starts_with("/v7/deployments") {
            (200, json!({"deployments": [{"uid": "dpl_1", "name": "site", "readyState": "ERROR",
                "url": "site.vercel.app", "meta": {"githubCommitSha": "abc"}}]}))
        } else {
            let mut events = vec![json!({"type": "stderr", "text": "error vc_TEST"})];
            events.extend((0..300).map(|i| json!({"type": "stderr", "payload": {"text": format!("{i} {}", "x".repeat(900))}})));
            (200, Value::Array(events))
        }
    })
    .await;
    let res = api(
        &bases,
        &hub,
        &user(&hub, ALICE),
        "get_deploy_status",
        json!({"project": "a&teamId=z"}),
    )
    .await;
    let out = parsed(&res);
    assert!(!text(&res).contains("vc_TEST"));
    let tail = out["deployments"][0]["build_log_tail"].as_array().unwrap();
    assert!(!tail.is_empty() && tail.len() <= 40);
    assert!(text(&res).len() < 8000);
    assert_eq!(out["deployments"][0]["commit"]["sha"], "abc");
    let hits = hits.lock().unwrap();
    assert!(hits[0].uri.contains("projectId=a%26teamId%3Dz"));
    assert!(
        hits[1]
            .uri
            .starts_with("/v3/deployments/dpl_1/events?direction=backward")
    );
}

#[tokio::test]
async fn trello_credentials_stay_in_the_header() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let (bases, hits) = mock(|uri| {
        if uri.starts_with("/1/cards") {
            (200, json!({"id": "c1", "name": "n"}))
        } else {
            (401, json!("invalid key"))
        }
    })
    .await;
    let alice = user(&hub, ALICE);
    parsed(
        &api(
            &bases,
            &hub,
            &alice,
            "create_trello_card",
            json!({"list_id": "abc", "name": "n"}),
        )
        .await,
    );
    let res = api(&bases, &hub, &alice, "list_trello_cards", json!({})).await;
    assert!(!failed(&res).contains("trtoken"));
    failed(
        &api(
            &bases,
            &hub,
            &alice,
            "list_trello_cards",
            json!({"list_id": "../x"}),
        )
        .await,
    );
    let hits = hits.lock().unwrap();
    assert_eq!(hits.len(), 2);
    for hit in hits.iter() {
        assert!(
            !hit.uri.contains("trkey") && !hit.uri.contains("trtoken"),
            "{}",
            hit.uri
        );
        assert_eq!(
            hit.headers["authorization"],
            "OAuth oauth_consumer_key=\"trkey\", oauth_token=\"trtoken\""
        );
    }
    assert_eq!(hits[0].body, json!({"idList": "abc", "name": "n"}));
}

// ---------- dashboard ----------

fn cookie(hub: &Hub, email: &str) -> String {
    let claims = json!({"email": email, "email_verified": true}).to_string();
    let id_token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims));
    let (_, session) = google_login_session(&id_token, &hub.state.env).unwrap();
    format!("mcp_pub_session={session}")
}

async fn post(hub: &Hub, uri: &str, cookie: &str, fields: &[(&str, &str)]) -> StatusCode {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    hub.app.clone().oneshot(req).await.unwrap().status()
}

async fn vault_of(hub: &Hub, email: &str) -> UserIntegrationConfig {
    load_vault(hub.db.as_ref(), &user(hub, email), &hub.state.env)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn cards_save_keep_and_disconnect_secrets() {
    let hub = hub();
    let session = cookie(&hub, BOB);
    let save = "/dashboard/integrations/trello/save";
    assert_eq!(post(&hub, save, "", &[]).await, StatusCode::UNAUTHORIZED);
    post(
        &hub,
        save,
        &session,
        &[
            ("trello_api_key", "KEY123456"),
            ("trello_token", "TOK987654"),
        ],
    )
    .await;
    post(
        &hub,
        save,
        &session,
        &[("trello_api_key", ""), ("trello_token", "")],
    )
    .await;
    post(
        &hub,
        "/dashboard/integrations/vercel/save",
        &session,
        &[("vercel_token", "VERCEL5555"), ("vercel_team_id", "team_1")],
    )
    .await;
    // Header injection is refused.
    post(&hub, save, &session, &[("trello_token", "a\", x=\"b")]).await;
    // The main vault form keeps them.
    post(
        &hub,
        "/dashboard/config",
        &session,
        &[("monitored_urls", "")],
    )
    .await;
    let cfg = vault_of(&hub, BOB).await;
    assert_eq!(cfg.developer.trello_token.as_deref(), Some("TOK987654"));
    assert_eq!(cfg.developer.vercel_team_id.as_deref(), Some("team_1"));

    let req = Request::builder()
        .uri("/dashboard")
        .header(header::COOKIE, &session)
        .body(Body::empty())
        .unwrap();
    let html = read_body_str(hub.app.clone().oneshot(req).await.unwrap()).await;
    assert!(html.contains(r#"id="integration-trello""#));
    for secret in ["KEY123456", "TOK987654", "VERCEL5555"] {
        assert!(!html.contains(secret));
    }

    post(
        &hub,
        "/dashboard/integrations/trello/disconnect",
        &session,
        &[],
    )
    .await;
    let cfg = vault_of(&hub, BOB).await;
    assert!(cfg.developer.trello_token.is_none() && cfg.developer.vercel_token.is_some());
}

#[tokio::test]
async fn connection_test_reports_without_credentials() {
    let hub = hub();
    connect(&hub.db, ALICE, &hub.state.env).await;
    let cfg = vault_of(&hub, ALICE).await;
    let (bases, _) = mock(|uri| {
        (
            if uri.starts_with("/v2/user") {
                401
            } else {
                200
            },
            json!({}),
        )
    })
    .await;
    let http = &hub.state.http;
    assert!(
        connections::test(&bases, http, &cfg, "github")
            .await
            .contains("succeeded")
    );
    assert!(
        connections::test(&bases, http, &cfg, "trello")
            .await
            .contains("succeeded")
    );
    let bad = connections::test(&bases, http, &cfg, "vercel").await;
    assert!(bad.contains("failed") && !bad.contains("vc_TEST"));
    let mut input = HashMap::new();
    input.insert("vercel_team_id".to_string(), String::new());
    let mut cfg = cfg;
    cfg.developer.vercel_team_id = Some("t".into());
    connections::apply(&mut cfg, "vercel", &input).unwrap();
    assert!(cfg.developer.vercel_team_id.is_none() && cfg.developer.vercel_token.is_some());
}
