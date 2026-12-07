use super::Hosting;
use crate::{ConfigField, FieldKind, IntegrationError, MemorySecrets, Registry, Secret};
use serde_json::json;
use std::{future::Future, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const GOOD: &str = "fixture-accepted-token";
const BAD: &str = "fixture-rejected-token";
const PRIVATE: &str = "fixture-private-provider-message";

struct Fixture {
    listener: TcpListener,
    registry: Registry,
    id: String,
}

impl Fixture {
    async fn new(mut provider: Hosting) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let id = provider.manifest.id.to_string();
        // Supply the origin only on this instance; never touch environment variables.
        provider.manifest.config.push(ConfigField::new(
            "test_origin",
            "Fixture origin",
            FieldKind::Text,
        ));
        let mut registry = Registry::new(Arc::new(MemorySecrets::default()));
        registry.add(Arc::new(provider)).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        registry
            .configure(&id, "test_origin", &origin)
            .await
            .unwrap();
        if id == "vercel" {
            registry.configure(&id, "team_id", "team_a").await.unwrap();
        }
        Self {
            listener,
            registry,
            id,
        }
    }

    // Keep accepting until the operation returns. An unexpected POST is a test
    // failure, not a connection-refused error that could look like a rejection.
    async fn one_get<T>(
        &self,
        path: &str,
        token: &str,
        status: u16,
        body: &str,
        operation: impl Future<Output = T>,
    ) -> T {
        let mut served = false;
        let server = async {
            let (stream, _) = self.listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert_eq!(line.trim_end(), format!("GET {path} HTTP/1.1"));
            let mut authorized = false;
            let mut versioned = false;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                if name.eq_ignore_ascii_case("authorization") {
                    authorized = value.trim() == format!("Bearer {token}");
                }
                if name.eq_ignore_ascii_case("accept") {
                    versioned = value.trim() == "application/vnd.heroku+json; version=3";
                }
            }
            assert!(authorized, "expected the supplied bearer credential");
            if self.id == "heroku" {
                assert!(versioned, "expected Heroku API v3");
            }
            let reply = format!("HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
            drop(reader);
            served = true;
            self.listener.accept().await.unwrap();
        };
        let output = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                biased;
                () = server => panic!("unexpected second hosting request"),
                result = operation => result,
            }
        })
        .await
        .expect("hosting fixture timed out");
        assert!(
            served,
            "operation returned without validating against the provider"
        );
        output
    }
}

#[tokio::test]
async fn connect_checks_candidate_and_reuses_only_an_accepted_token() {
    for (provider, path, success) in [
        (Hosting::heroku(), "/apps", "[]"),
        (Hosting::render(), "/v1/services?limit=20", "[]"),
        (
            Hosting::vercel(),
            "/v10/projects?teamId=team_a&limit=20",
            r#"{"projects":[],"pagination":{"next":null}}"#,
        ),
    ] {
        let f = Fixture::new(provider).await;
        let rejected = json!({"message":format!("{BAD}: {PRIVATE}")}).to_string();
        for already_connected in [false, true] {
            let err = f
                .one_get(
                    path,
                    BAD,
                    401,
                    &rejected,
                    f.registry.connect(&f.id, Secret::new(BAD)),
                )
                .await
                .unwrap_err();
            assert!(matches!(err, IntegrationError::Http { status: 401, .. }));
            let diagnostic = format!("{err} {err:?}");
            for private in [BAD, GOOD, PRIVATE] {
                assert!(!diagnostic.contains(private));
            }
            let stored = f.registry.stored_secret(&f.id).unwrap();
            if already_connected {
                assert!(stored.unwrap().expose() == GOOD);
            } else {
                assert!(stored.is_none());
                f.one_get(
                    path,
                    GOOD,
                    200,
                    success,
                    f.registry.connect(&f.id, Secret::new(GOOD)),
                )
                .await
                .unwrap();
                assert!(f.registry.stored_secret(&f.id).unwrap().unwrap().expose() == GOOD);
            }
        }
        // No candidate supplied: health must get the previously accepted key from storage.
        f.one_get(path, GOOD, 200, success, f.registry.test(&f.id))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn stored_token_checks_target_identity_without_posting_on_mismatch() {
    const APP: &str = "12345678-1234-1234-1234-123456789abc";
    let f = Fixture::new(Hosting::heroku()).await;
    f.one_get(
        "/apps",
        GOOD,
        200,
        "[]",
        f.registry.connect(&f.id, Secret::new(GOOD)),
    )
    .await
    .unwrap();
    let args = json!({"target_id": APP, "target_name": "app",
        "source_url": "https://example.invalid/archive.tgz",
        "source_checksum": format!("SHA256:{}", "a".repeat(64))});
    for actual in [
        json!({"id": APP, "name": "another-app"}),
        json!({"id": "abcdef01-1234-1234-1234-123456789abc", "name": "app"}),
    ] {
        let err = f
            .one_get(
                &format!("/apps/{APP}"),
                GOOD,
                200,
                &actual.to_string(),
                f.registry
                    .call(&f.id, "deploy", args.clone(), ("agent", None)),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, IntegrationError::BadArgs { .. }));
    }
}
