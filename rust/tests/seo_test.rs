//! What search engines and link previews see.
mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

use common::{read_body_str, setup_app};

const BASE: &str = "https://mcp.example.com";
const NOINDEX: &str = r#"<meta name="robots" content="noindex" />"#;

async fn get(app: &Router, uri: &str) -> (StatusCode, String, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let kind = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_string());
    (
        resp.status(),
        kind.unwrap_or_default(),
        read_body_str(resp).await,
    )
}

#[tokio::test]
async fn robots_and_sitemap_list_the_public_pages_only() {
    let (app, _, _) = setup_app(60);
    let (status, kind, robots) = get(&app, "/robots.txt").await;
    assert_eq!(status, StatusCode::OK);
    assert!(kind.starts_with("text/plain"));
    assert!(robots.contains(&format!("Sitemap: {BASE}/sitemap.xml")));
    // Blocking it would hide its noindex.
    assert!(!robots.contains("Disallow: /dashboard"));

    let (status, kind, map) = get(&app, "/sitemap.xml").await;
    assert_eq!(status, StatusCode::OK);
    assert!(kind.starts_with("application/xml"));
    for path in ["/", "/id", "/privacy", "/terms"] {
        assert!(map.contains(&format!("<loc>{BASE}{path}</loc>")), "{path}");
        assert_eq!(get(&app, path).await.0, StatusCode::OK, "{path}");
    }
    assert!(!map.contains("dashboard"));
}

#[tokio::test]
async fn each_language_has_its_own_address_and_text() {
    let (app, _, _) = setup_app(60);
    let (_, _, en) = get(&app, "/").await;
    let (_, _, id) = get(&app, "/id").await;
    for page in [&en, &id] {
        assert!(page.contains(&format!(
            r#"<link rel="alternate" hreflang="en" href="{BASE}/" />"#
        )));
        assert!(page.contains(&format!(
            r#"<link rel="alternate" hreflang="id" href="{BASE}/id" />"#
        )));
        assert!(!page.contains(NOINDEX));
    }
    assert!(en.contains(&format!(r#"<link rel="canonical" href="{BASE}/" />"#)));
    assert!(id.contains(&format!(r#"<link rel="canonical" href="{BASE}/id" />"#)));
    assert!(en.contains(r#"<html lang="en""#) && en.contains(">All tools</h2>"));
    assert!(id.contains(r#"<html lang="id""#) && id.contains(">Semua tool</h2>"));
    assert!(!id.contains(">All tools</h2>"));
}

#[tokio::test]
async fn structured_data_is_valid_json_and_the_preview_image_exists() {
    let (app, _, _) = setup_app(60);
    let (_, _, page) = get(&app, "/").await;
    let json = page
        .split(r#"<script type="application/ld+json">"#)
        .nth(1)
        .and_then(|s| s.split("</script>").next())
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(data["@graph"][0]["name"], "Personal MCP Hub");
    assert!(page.contains(&format!(
        r#"<meta property="og:image" content="{BASE}/og.png" />"#
    )));
    let req = Request::builder()
        .uri("/og.png")
        .body(Body::empty())
        .unwrap();
    let image = app.clone().oneshot(req).await.unwrap();
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(image.headers()[header::CONTENT_TYPE], "image/png");
}

#[tokio::test]
async fn private_pages_stay_out_of_search() {
    let (app, _, _) = setup_app(60);
    let (_, _, login) = get(&app, "/dashboard").await;
    assert!(login.contains(NOINDEX) && !login.contains("canonical"));
}
