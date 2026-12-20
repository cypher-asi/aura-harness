use super::*;
use crate::uploads::{ApiCopy, NewAttachment, UploadData, UploadStore};
use crate::web::test_server::{Reply, Seen, TestServer};
use std::path::Path;

const TOKEN: &str = "zid-access-token";

struct Fixed(Option<&'static str>);

#[async_trait::async_trait]
impl SignIn for Fixed {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        self.0.map(|token| Zeroizing::new(token.to_string()))
    }
}

fn store(root: &Path, server: &TestServer, token: Option<&'static str>) -> UploadStore {
    let api = UploadApi::new(&server.url("/"), Arc::new(Fixed(token))).unwrap();
    UploadStore::new(root).with_api(Some(api))
}

fn receipt(bytes: usize) -> Reply {
    let mut reply = Reply::ok(
        "application/json",
        serde_json::json!({ "bytes": bytes }).to_string(),
    );
    reply.status = 201;
    reply
}

fn json_error(status: u16, code: &str, message: &str) -> Reply {
    let mut reply = Reply::ok(
        "application/json",
        serde_json::json!({ "error": { "code": code, "message": message } }).to_string(),
    );
    reply.status = status;
    reply
}

/// The bytes of [`png`].
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn png() -> NewAttachment<'static> {
    NewAttachment {
        name: "shot #1.png",
        media_type: "image/png",
        kind: AttachmentKind::Image,
        label: 1,
        data: UploadData::Bytes(PNG),
    }
}

async fn staged(store: &UploadStore, attachment: NewAttachment<'_>) -> AttachmentRef {
    store.stage_all(7, &[attachment]).await.unwrap().remove(0)
}

fn path_of(reference: &AttachmentRef) -> String {
    format!(
        "/v1/uploads/{}/{}",
        reference.upload_id,
        reference.name.replace(' ', "%20").replace('#', "%23")
    )
}

#[tokio::test]
async fn a_copy_goes_to_aura_api_signed_in_and_reads_back_from_another_computer() {
    let data = PNG;
    let server = TestServer::respond(move |seen: &Seen| match seen.method.as_str() {
        "PUT" => receipt(seen.raw_body.len()),
        _ => Reply::ok("application/octet-stream", data),
    })
    .await;
    let here = tempfile::tempdir().unwrap();
    let local = store(here.path(), &server, Some(TOKEN));
    let reference = staged(&local, png()).await;

    let copied = local
        .copy_to_api(std::slice::from_ref(&reference), &[data])
        .await;

    assert_eq!(copied.unwrap(), ApiCopy::Stored);
    let put = &server.requests()[0];
    assert_eq!(put.method, "PUT");
    assert_eq!(put.path_and_query, path_of(&reference));
    assert_eq!(put.header("authorization"), Some("Bearer zid-access-token"));
    assert_eq!(put.header("content-type"), Some("image/png"));
    assert_eq!(put.raw_body, data);

    let elsewhere = tempfile::tempdir().unwrap();
    let other = store(elsewhere.path(), &server, Some(TOKEN));
    assert_eq!(other.read(&reference).await.unwrap(), data);
    let get = &server.requests()[1];
    assert_eq!(get.method, "GET");
    assert_eq!(get.path_and_query, path_of(&reference));
}

#[tokio::test]
async fn a_file_goes_as_octet_stream_whatever_its_type() {
    let server = TestServer::respond(|seen: &Seen| receipt(seen.raw_body.len())).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, Some(TOKEN));
    let file = NewAttachment {
        name: "page.html",
        media_type: "text/html",
        kind: AttachmentKind::File,
        label: 1,
        data: UploadData::Bytes(b"<p>"),
    };
    let reference = staged(&store, file).await;
    store.copy_to_api(&[reference], &[b"<p>"]).await.unwrap();
    assert_eq!(
        server.requests()[0].header("content-type"),
        Some("application/octet-stream")
    );
}

#[tokio::test]
async fn without_a_sign_in_nothing_is_sent() {
    let server = TestServer::respond(|seen: &Seen| receipt(seen.raw_body.len())).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, None);
    let reference = staged(&store, png()).await;

    let copied = store
        .copy_to_api(std::slice::from_ref(&reference), &[PNG])
        .await;

    assert_eq!(copied.unwrap(), ApiCopy::NotSignedIn);
    store.ensure_durable(&reference).await.unwrap();
    assert!(server.requests().is_empty());
    std::fs::remove_file(store.local_path(&reference).unwrap()).unwrap();
    assert!(matches!(
        store.read(&reference).await,
        Err(UploadError::NotSignedIn)
    ));
}

#[tokio::test]
async fn a_refused_sign_in_says_to_sign_in_again() {
    let server = TestServer::respond(|_: &Seen| {
        json_error(401, "UNAUTHORIZED", "sign in to Aura and send the token")
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, Some(TOKEN));
    let reference = staged(&store, png()).await;

    let error = store.copy_to_api(&[reference], &[PNG]).await.unwrap_err();

    assert!(matches!(error, UploadError::ApiUnauthorized));
    assert!(
        error.to_string().contains("sign out and in again"),
        "{error}"
    );
}

#[tokio::test]
async fn session_probe_classifies_the_status_without_exposing_the_account() {
    const ID: &str = "aa5b87be-beda-471f-b3ab-d950fddf0c42";
    for (status, expected) in [
        (401, "shared_session_rejection"),
        (200, "upload_specific"),
        (299, "upload_specific"),
        (403, "inconclusive"),
        (503, "inconclusive"),
    ] {
        let server = TestServer::respond(move |_: &Seen| {
            let mut reply = Reply::status(status, "private-account@example.test");
            reply.headers.push(("X-Request-Id".into(), ID.into()));
            reply
        })
        .await;
        let api = UploadApi::new(&server.url("/"), Arc::new(Fixed(Some(TOKEN)))).unwrap();
        let auth = api.authorization().await.unwrap().unwrap();
        let probe = api.session_probe(auth).await;

        assert_eq!(probe.status, Some(status));
        assert_eq!(probe.classification(), expected);
        assert_eq!(probe.request_id, Some(uuid::Uuid::parse_str(ID).unwrap()));
        let shown = format!("{probe:?}");
        assert!(!shown.contains("private-account"));
        assert!(!shown.contains(TOKEN));
    }
}

#[tokio::test]
async fn session_probe_drops_untrusted_ids_including_an_echoed_uuid_bearer() {
    const ID: &str = "aa5b87be-beda-471f-b3ab-d950fddf0c42";
    for (token, id, duplicate) in [
        (TOKEN, "private-account@example.test", false),
        (TOKEN, ID, true),
        (ID, ID, false),
        ("AA5B87BE-BEDA-471F-B3AB-D950FDDF0C42", ID, false),
        (
            "prefix.aa5b87be-beda-471f-b3ab-d950fddf0c42.suffix",
            ID,
            false,
        ),
    ] {
        let server = TestServer::respond(move |_: &Seen| {
            let mut reply = Reply::status(401, token);
            reply.headers.push(("X-Request-Id".into(), id.into()));
            if duplicate {
                reply.headers.push(("X-Request-Id".into(), id.into()));
            }
            reply
        })
        .await;
        let api = UploadApi::new(&server.url("/"), Arc::new(Fixed(Some(token)))).unwrap();
        let auth = api.authorization().await.unwrap().unwrap();
        let probe = api.session_probe(auth).await;

        assert_eq!(probe.status, Some(401));
        assert_eq!(probe.request_id, None);
        assert!(!format!("{probe:?}").contains(token));
    }
}

#[tokio::test]
async fn session_probe_reuses_the_upload_bearer_without_retry_and_keeps_the_local_copy() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting(AtomicUsize);

    #[async_trait::async_trait]
    impl SignIn for Counting {
        async fn bearer(&self) -> Option<Zeroizing<String>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Some(Zeroizing::new(TOKEN.to_string()))
        }
    }

    let server = TestServer::respond(|seen: &Seen| match seen.method.as_str() {
        "PUT" => Reply::status(401, TOKEN),
        _ => Reply::status(200, "private-account@example.test"),
    })
    .await;
    let sign_in = Arc::new(Counting(AtomicUsize::new(0)));
    let api = UploadApi::new(&server.url("/"), sign_in.clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path()).with_api(Some(api));
    let reference = staged(&store, png()).await;

    let result = store
        .copy_to_api(std::slice::from_ref(&reference), &[PNG])
        .await;

    assert!(matches!(result, Err(UploadError::ApiUnauthorized)));
    assert_eq!(store.read(&reference).await.unwrap(), PNG);
    assert_eq!(sign_in.0.load(Ordering::Relaxed), 1);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "PUT");
    assert_eq!(requests[0].path_and_query, path_of(&reference));
    assert_eq!(requests[1].method, "GET");
    assert_eq!(requests[1].path_and_query, "/v1/me");
    assert!(requests[1].raw_body.is_empty());
    for request in requests {
        assert_eq!(
            request.header("authorization"),
            Some("Bearer zid-access-token")
        );
    }
}

#[tokio::test]
async fn a_refusal_names_the_status_code_and_message_but_never_the_token() {
    let server =
        TestServer::respond(|_: &Seen| json_error(413, "TOO_LARGE", "an image may be 3.75 MiB"))
            .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, Some(TOKEN));
    let reference = staged(&store, png()).await;

    let error = store
        .copy_to_api(&[reference], &[PNG])
        .await
        .unwrap_err()
        .to_string();

    assert_eq!(
        error,
        "aura-api refused the upload (HTTP 413, TOO_LARGE): an image may be 3.75 MiB"
    );
    assert!(!error.contains(TOKEN));
}

#[tokio::test]
async fn an_unreachable_aura_api_is_named() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let dir = tempfile::tempdir().unwrap();
    let api = UploadApi::new(&origin, Arc::new(Fixed(Some(TOKEN)))).unwrap();
    let store = UploadStore::new(dir.path()).with_api(Some(api));
    let reference = staged(&store, png()).await;

    let error = store
        .copy_to_api(std::slice::from_ref(&reference), &[PNG])
        .await
        .unwrap_err();

    assert!(
        matches!(&error, UploadError::ApiUnreachable { origin: named } if *named == origin),
        "{error}"
    );
    store.ensure_durable(&reference).await.unwrap();
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let leak = TestServer::respond(|_: &Seen| Reply::ok("text/plain", "")).await;
    let target = leak.url("/leak");
    let server = TestServer::respond(move |_: &Seen| Reply::redirect(&target)).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, Some(TOKEN));
    let reference = staged(&store, png()).await;
    std::fs::remove_file(store.local_path(&reference).unwrap()).unwrap();

    assert!(store.read(&reference).await.is_err());
    assert!(leak.requests().is_empty());
}

#[tokio::test]
async fn forwarding_backfills_a_missing_copy_and_refuses_a_changed_one() {
    let server = TestServer::respond(|seen: &Seen| match seen.method.as_str() {
        "PUT" => receipt(seen.raw_body.len()),
        _ => Reply::status(404, "not found"),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &server, Some(TOKEN));
    let reference = staged(&store, png()).await;

    store.ensure_durable(&reference).await.unwrap();
    let methods: Vec<String> = server.requests().into_iter().map(|s| s.method).collect();
    assert_eq!(methods, ["GET", "PUT"]);

    let changed = TestServer::respond(|_: &Seen| {
        Reply::ok(
            "application/octet-stream",
            b"\x89PNG\r\n\x1a\nRESt".to_vec(),
        )
    })
    .await;
    let store = self::store(dir.path(), &changed, Some(TOKEN));
    let error = store.ensure_durable(&reference).await.unwrap_err();
    assert!(error.to_string().contains("differs"), "{error}");
}

#[test]
fn only_an_https_origin_or_a_local_one_is_taken() {
    let sign_in: Arc<dyn SignIn> = Arc::new(Fixed(None));
    let origin =
        |raw: &str| UploadApi::new(raw, Arc::clone(&sign_in)).map(|api| api.origin().to_string());
    assert_eq!(
        origin("https://aura-api.example.com/").unwrap(),
        "https://aura-api.example.com"
    );
    assert_eq!(
        origin("https://api.example/some/path").unwrap(),
        "https://api.example"
    );
    assert_eq!(
        origin("http://127.0.0.1:8080").unwrap(),
        "http://127.0.0.1:8080"
    );
    assert!(origin("http://aura-api.example.com").is_err());
    assert!(origin("https://user:pw@api.example").is_err());
    assert!(origin("not a url").is_err());
}

#[test]
fn the_debug_form_shows_the_origin_only() {
    let api = UploadApi::new("https://api.example", Arc::new(Fixed(Some(TOKEN)))).unwrap();
    let shown = format!("{api:?}");
    assert!(shown.contains("https://api.example"), "{shown}");
    assert!(!shown.contains(TOKEN));
}
