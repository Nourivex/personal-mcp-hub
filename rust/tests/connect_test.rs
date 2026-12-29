//! One-click connections (OAuth). Nothing here leaves 127.0.0.1.
mod common;

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Form;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use common::{MockDb, read_body_str, test_env};
use personal_mcp_hub::app::build_router;
use personal_mcp_hub::dashboard::connect::{exchange_github, exchange_openrouter, save_openrouter};
use personal_mcp_hub::oauth::create_dashboard_session_token;
use personal_mcp_hub::services::automation_config::ai_target;
use personal_mcp_hub::services::vault::{UserIntegrationConfig, get_user_vault_config};
use personal_mcp_hub::state::AppState;

const ALICE: &str = "alice@example.com";
const BOB: &str = "bob@example.com";

fn hub(configured: bool) -> (Router, Arc<AppState>) {
    let mut env = test_env(10_000);
    if configured {
        env.github_oauth_client_id = "gh-client".to_string();
        env.github_oauth_client_secret = "gh-secret-value".to_string();
        env.trello_api_key = "trello-app-key".to_string();
    }
    let state = AppState::new(env, Arc::new(MockDb::default()), PathBuf::from("../public"));
    (build_router(state.clone()), state)
}

fn session(email: &str, state: &AppState) -> String {
    let token = create_dashboard_session_token(email, "user", None, &state.env.mcp_secret_token);
    format!("mcp_pub_session={token}")
}

async fn get(app: &Router, uri: &str, cookie: &str) -> Response {
    let req = Request::builder().uri(uri).header(header::COOKIE, cookie);
    app.clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn post_form(app: &Router, uri: &str, cookie: &str, body: String) -> Response {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    app.clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap()
}

fn location(resp: &Response) -> String {
    resp.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string()
}

fn cookie(resp: &Response, name: &str) -> String {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .and_then(|v| v.split(';').next())
        .unwrap_or_else(|| panic!("cookie {name}"))
        .to_string()
}

fn param(url: &str, name: &str) -> String {
    let url = url::Url::parse(url).unwrap();
    url.query_pairs()
        .find(|(k, _)| k == name)
        .unwrap_or_else(|| panic!("param {name}"))
        .1
        .into_owned()
}

/// The signed cookie is readable by its owner; the challenge must match its verifier.
fn verifier(connect_cookie: &str) -> String {
    let payload = connect_cookie
        .split_once('=')
        .unwrap()
        .1
        .split('.')
        .next()
        .unwrap();
    let json: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
    json["verifier"].as_str().unwrap().to_string()
}

async fn vault(state: &AppState, email: &str) -> Option<UserIntegrationConfig> {
    get_user_vault_config(state.db.as_ref(), Some(email), &state.env)
        .await
        .unwrap()
}

#[tokio::test]
async fn starting_needs_a_login_and_a_configured_service() {
    let (app, state) = hub(false);
    let resp = get(&app, "/dashboard/connect/ai", "").await;
    assert_eq!(location(&resp), "/dashboard");

    let alice = session(ALICE, &state);
    for service in ["github", "trello", "vercel", "nope"] {
        let resp = get(&app, &format!("/dashboard/connect/{service}"), &alice).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{service}");
    }
    let page = read_body_str(get(&app, "/dashboard", &alice).await).await;
    assert!(page.contains(r#"href="/dashboard/connect/ai""#));
    assert!(!page.contains(r#"href="/dashboard/connect/github""#));

    let (app, state) = hub(true);
    let page = read_body_str(get(&app, "/dashboard", &session(ALICE, &state)).await).await;
    for service in ["ai", "github", "trello"] {
        assert!(
            page.contains(&format!(r#"href="/dashboard/connect/{service}""#)),
            "{service}"
        );
    }
    assert!(!page.contains("gh-secret-value"));
}

#[tokio::test]
async fn redirects_carry_pkce_and_state_but_never_the_verifier_or_secret() {
    let (app, state) = hub(true);
    let alice = session(ALICE, &state);
    for (service, host) in [("ai", "openrouter.ai"), ("github", "github.com")] {
        let resp = get(&app, &format!("/dashboard/connect/{service}"), &alice).await;
        let url = location(&resp);
        assert_eq!(url::Url::parse(&url).unwrap().host_str(), Some(host));
        let verifier = verifier(&cookie(&resp, "mcp_connect"));
        assert!(verifier.len() >= 43);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(param(&url, "code_challenge"), expected);
        assert_eq!(param(&url, "code_challenge_method"), "S256");
        assert!(!url.contains(&verifier) && !url.contains("gh-secret-value"));
    }
    let url = location(&get(&app, "/dashboard/connect/trello", &alice).await);
    assert_eq!(param(&url, "key"), "trello-app-key");
    assert_eq!(param(&url, "callback_method"), "fragment");
    assert!(param(&url, "return_url").contains("/dashboard/connect/trello/callback?state="));
}

#[tokio::test]
async fn a_callback_without_the_matching_state_changes_nothing() {
    let (app, state) = hub(true);
    let alice = session(ALICE, &state);
    let start = get(&app, "/dashboard/connect/github", &alice).await;
    let started = cookie(&start, "mcp_connect");
    let good = param(&location(&start), "state");

    let cases = [
        (alice.clone(), "code=x&state=y".to_string()),
        (
            format!("{alice}; {started}"),
            "code=x&state=wrong".to_string(),
        ),
        (
            format!("{alice}; {started}"),
            format!("error=access_denied&state={good}"),
        ),
        // Started by Alice, finished in Bob's session.
        (
            format!("{}; {started}", session(BOB, &state)),
            format!("code=x&state={good}"),
        ),
    ];
    for (cookies, query) in cases {
        let uri = format!("/dashboard/connect/github/callback?{query}");
        let resp = get(&app, &uri, &cookies).await;
        assert_eq!(location(&resp), "/dashboard#integrations", "{query}");
        let notice = cookie(&resp, "mcp_cfg_notice");
        assert!(notice.contains("not"), "{notice}");
    }
    assert!(vault(&state, ALICE).await.is_none() && vault(&state, BOB).await.is_none());
}

#[tokio::test]
async fn trello_token_is_saved_only_for_the_account_that_started() {
    let (app, state) = hub(true);
    let alice = session(ALICE, &state);
    let start = get(&app, "/dashboard/connect/trello", &alice).await;
    let started = cookie(&start, "mcp_connect");
    let nonce = param(&param(&location(&start), "return_url"), "state");
    let uri = "/dashboard/connect/trello/callback";

    let page = get(&app, uri, &alice).await;
    assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");

    let body = |state: &str| format!("token=ATTAabc123&state={state}");
    post_form(&app, uri, &alice, body(&nonce)).await;
    post_form(&app, uri, &format!("{alice}; {started}"), body("wrong")).await;
    let bob = format!("{}; {started}", session(BOB, &state));
    post_form(&app, uri, &bob, body(&nonce)).await;
    assert!(vault(&state, ALICE).await.is_none() && vault(&state, BOB).await.is_none());

    post_form(&app, uri, &format!("{alice}; {started}"), body(&nonce)).await;
    let dev = vault(&state, ALICE).await.unwrap().developer;
    assert_eq!(dev.trello_api_key.as_deref(), Some("trello-app-key"));
    assert_eq!(dev.trello_token.as_deref(), Some("ATTAabc123"));
}

#[tokio::test]
async fn a_corrupt_vault_is_never_overwritten() {
    let (app, state) = hub(true);
    state.db.upsert_user_config(ALICE, "corrupt").await.unwrap();
    let alice = session(ALICE, &state);
    let start = get(&app, "/dashboard/connect/trello", &alice).await;
    let nonce = param(&param(&location(&start), "return_url"), "state");
    let cookies = format!("{alice}; {}", cookie(&start, "mcp_connect"));
    let body = format!("token=ATTAabc123&state={nonce}");
    post_form(&app, "/dashboard/connect/trello/callback", &cookies, body).await;
    let raw = state.db.get_user_config_encrypted(ALICE).await.unwrap();
    assert_eq!(raw.as_deref(), Some("corrupt"));
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

#[tokio::test]
async fn codes_are_exchanged_and_refusals_are_errors() {
    type Fields = std::collections::HashMap<String, String>;
    let github = |Form(f): Form<Fields>| async move {
        // GitHub answers 200 for refused codes too.
        Json(match f["code"].as_str() {
            "good" if f["code_verifier"] == "v" && f["client_secret"] == "gh-secret-value" => {
                json!({"access_token": "gho_abc", "scope": "repo"})
            }
            "expiring" => json!({"access_token": "ghu_abc", "expires_in": 28800}),
            _ => json!({"error": "bad_verification_code"}),
        })
    };
    let router_key = |Json(b): Json<Value>| async move {
        if b["code"] == "good" && b["code_verifier"] == "v" && b["code_challenge_method"] == "S256"
        {
            (StatusCode::OK, Json(json!({"key": "sk-or-v1-abc"})))
        } else {
            (StatusCode::FORBIDDEN, Json(json!({"error": "no"})))
        }
    };
    let base = serve(
        Router::new()
            .route("/gh", post(github))
            .route("/or", post(router_key)),
    )
    .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let (_, state) = hub(true);

    let gh = format!("{base}/gh");
    assert_eq!(
        exchange_github(&http, &gh, &state.env, "good", "v")
            .await
            .unwrap(),
        "gho_abc"
    );
    assert!(
        exchange_github(&http, &gh, &state.env, "bad", "v")
            .await
            .is_err()
    );
    assert!(
        exchange_github(&http, &gh, &state.env, "expiring", "v")
            .await
            .is_err()
    );

    let or = format!("{base}/or");
    assert_eq!(
        exchange_openrouter(&http, &or, "good", "v").await.unwrap(),
        "sk-or-v1-abc"
    );
    assert!(exchange_openrouter(&http, &or, "bad", "v").await.is_err());
}

#[test]
fn openrouter_key_goes_only_to_openrouter() {
    let mut cfg = UserIntegrationConfig::default();
    save_openrouter(&mut cfg, "sk-or-v1-abc").unwrap();
    let target = ai_target(&cfg).unwrap();
    assert_eq!(target.base.as_str(), "https://openrouter.ai/api/v1/");
    assert_eq!(
        (target.key, target.model),
        ("sk-or-v1-abc", "openrouter/free")
    );
}
