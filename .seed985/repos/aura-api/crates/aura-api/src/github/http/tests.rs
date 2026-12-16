//! [`HttpGithub`] against a stub GitHub on `127.0.0.1:0`.

use super::*;
use crate::github::api::{GithubApi, MintAsk, RepoName, RepoTarget};
use axum::extract::{Path, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const PKCS1: &str = include_str!("../test_key.pem");

/// Whether a request carried the App's JWT and GitHub's headers.
fn app_call(headers: &HeaderMap) -> bool {
    let auth = headers[header::AUTHORIZATION].to_str().unwrap_or_default();
    auth.starts_with("Bearer ey")
        && headers[header::ACCEPT] == "application/vnd.github+json"
        && headers["x-github-api-version"] == API_VERSION
        && headers[header::USER_AGENT]
            .to_str()
            .unwrap_or_default()
            .starts_with("aura-api/")
}

/// The App side of the stub, counting `GET /app`.
fn app_routes(app_calls: Arc<AtomicUsize>) -> Router {
    Router::new()
        .route(
            "/app",
            get(move |headers: HeaderMap| async move {
                app_calls.fetch_add(1, Ordering::SeqCst);
                assert!(app_call(&headers));
                Json(json!({ "id": 4242, "slug": "aura-test" }))
            }),
        )
        .route(
            "/users/{bot}",
            get(|Path(bot): Path<String>| async move {
                assert_eq!(bot, "aura-test[bot]");
                Json(json!({ "id": 99 }))
            }),
        )
        .route(
            "/repos/{owner}/{name}/installation",
            get(|Path((owner, _)): Path<(String, String)>| async move {
                if owner == "none" {
                    return (
                        StatusCode::NOT_FOUND,
                        Json(json!({ "message": "Not Found" })),
                    );
                }
                let answer = json!({ "id": 5, "account": { "login": owner },
                    "permissions": { "contents": "write", "statuses": "read" } });
                (StatusCode::OK, Json(answer))
            }),
        )
}

/// The user-token and OAuth side of the stub.
fn user_routes() -> Router {
    Router::new()
        .route(
            "/app/installations/{id}/access_tokens",
            post(|Json(body): Json<Value>| async move {
                if body["permissions"]["statuses"] == "write" {
                    let refusal = json!({ "message": "The permissions requested are not granted to this installation.",
                        "documentation_url": "https://docs.github.com", "token": "never" });
                    return (StatusCode::UNPROCESSABLE_ENTITY, Json(refusal));
                }
                assert_eq!(body["repositories"], json!(["app"]));
                let answer = json!({ "token": "ghs_x", "expires_at": "2030-01-01T00:00:00Z",
                    "permissions": body["permissions"],
                    "repositories": [{ "id": 11, "full_name": "acme/app" }] });
                (StatusCode::CREATED, Json(answer))
            }),
        )
        .route(
            "/user/installations",
            get(|Query(query): Query<HashMap<String, String>>| async move {
                let page: u64 = query["page"].parse().unwrap();
                let count = if page == 1 { 100 } else { 1 };
                let items: Vec<Value> = (0..count)
                    .map(|i| json!({ "id": page * 1000 + i, "account": { "login": "acme" } }))
                    .collect();
                Json(json!({ "total_count": 101, "installations": items }))
            }),
        )
        .route(
            "/repos/{owner}/{name}/collaborators/{login}/permission",
            get(|| async {
                Json(json!({ "permission": "write", "role_name": "custom-role",
                    "user": { "id": 7, "login": "octo" } }))
            }),
        )
        .route(
            "/login/oauth/access_token",
            post(|| async {
                Json(json!({ "error": "bad_verification_code",
                    "error_description": "The code passed is incorrect or expired." }))
            }),
        )
}

async fn stub(app_calls: Arc<AtomicUsize>) -> String {
    let router = app_routes(app_calls).merge(user_routes());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    origin
}

async fn client() -> (HttpGithub, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let origin = stub(Arc::clone(&calls)).await;
    let urls = GithubUrls {
        api: origin.clone(),
        web: origin,
    };
    let key = AppKey::from_pem(4242, PKCS1).unwrap();
    let github = HttpGithub::new(key, "Iv1.c", Secret::new("hush"), urls).unwrap();
    (github, calls)
}

#[tokio::test]
async fn the_app_and_its_bot_are_read_once() {
    let (github, calls) = client().await;
    for _ in 0..2 {
        let app = github.app().await.unwrap();
        assert_eq!(app.slug, "aura-test");
        assert_eq!(app.bot_id, Some(99));
        assert_eq!(app.app_id, Some(4242));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!format!("{github:?}").contains("hush"));
}

#[tokio::test]
async fn an_installation_keeps_its_permissions_and_none_is_404() {
    let (github, _) = client().await;
    let repo = RepoName::parse("acme/app").unwrap();
    let installation = github.repo_installation(&repo).await.unwrap().unwrap();
    assert_eq!(installation.id, 5);
    assert_eq!(installation.account, "acme");
    assert!(installation.writes("contents"));
    assert!(!installation.writes("statuses"));
    let none = RepoName::parse("none/app").unwrap();
    assert_eq!(github.repo_installation(&none).await.unwrap(), None);
}

#[tokio::test]
async fn a_mint_reads_the_token_and_a_refusal_keeps_only_githubs_message() {
    let (github, _) = client().await;
    let mut ask = MintAsk {
        installation_id: 5,
        repository: RepoTarget::Name("app".into()),
        permissions: [("contents".to_string(), "write".to_string())].into(),
    };
    let minted = github.mint(&ask).await.unwrap();
    assert_eq!(minted.token.expose(), "ghs_x");
    assert_eq!(minted.repository_id, 11);
    assert_eq!(minted.full_name, "acme/app");
    assert_eq!(minted.expires_at_ms, 1_893_456_000_000);
    ask.permissions.insert("statuses".into(), "write".into());
    let refused = github.mint(&ask).await.unwrap_err();
    assert!(refused.is_status(422), "{refused}");
    let text = refused.to_string();
    assert!(text.contains("not granted"), "{text}");
    assert!(
        !text.contains("never") && !text.contains("docs.github"),
        "{text}"
    );
}

#[tokio::test]
async fn lists_are_read_page_by_page() {
    let (github, _) = client().await;
    let installations = github
        .user_installations(&GhToken::new("gho_x"))
        .await
        .unwrap();
    assert_eq!(installations.len(), 101);
    assert_eq!(installations[100].id, 2000);
}

#[tokio::test]
async fn a_custom_role_reads_as_its_permission() {
    let (github, _) = client().await;
    let repo = RepoName::parse("acme/app").unwrap();
    let collaborator = github
        .collaborator(&GhToken::new("ghs_x"), &repo, "octo")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(collaborator.user_id, 7);
    assert_eq!(collaborator.role, "write");
    assert_eq!(
        github
            .collaborator(&GhToken::new("ghs_x"), &repo, "a/b")
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn a_bad_code_is_refused_with_githubs_description() {
    let (github, _) = client().await;
    let refused = github.exchange_code("nope").await.unwrap_err();
    assert!(
        refused.to_string().contains("incorrect or expired"),
        "{refused}"
    );
    assert!(!refused.to_string().contains("hush"));
}

#[tokio::test]
async fn an_unreachable_github_is_a_transport_error() {
    let urls = GithubUrls {
        api: "http://127.0.0.1:1".into(),
        web: "http://127.0.0.1:1".into(),
    };
    let key = AppKey::from_pem(1, PKCS1).unwrap();
    let github = HttpGithub::new(key, "c", Secret::new("s"), urls).unwrap();
    let error = github.user(&GhToken::new("gho_x")).await.unwrap_err();
    assert!(matches!(error, GithubError::Transport { .. }), "{error}");
}
