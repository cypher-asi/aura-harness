//! Commits and the changes feed: versions, conflicts, missing contents,
//! deletions, paging, and malformed requests.

use super::{
    call, changes, code, commit, deletion, fixture, get_object, library, put_object, sha, upload,
};
use crate::support::GOOD_TOKEN;
use axum::http::StatusCode;
use serde_json::{json, Value};

const UNKNOWN: &str = "0190a6c0-0000-7000-8000-000000000001";

#[tokio::test]
async fn a_commit_lands_in_the_feed_and_its_contents_read_back() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    assert_eq!(
        put_object(&fx.app, GOOD_TOKEN, b"hello").await.0,
        StatusCode::CREATED
    );
    let again = put_object(&fx.app, GOOD_TOKEN, b"hello").await.0;
    assert_eq!(again, StatusCode::OK, "kept already");
    let asked = json!({ "hashes": [sha(b"hello"), sha(b"other"), sha(b"hello")] });
    let uri = "/v1/notes/objects/missing";
    let (_, missing) = call(&fx.app, "POST", uri, GOOD_TOKEN, Some(asked)).await;
    assert_eq!(missing["missing"], json!([sha(b"other")]));

    let (status, done) = commit(
        &fx.app,
        GOOD_TOKEN,
        &id,
        json!([upload("a.md", 0, b"hello")]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ok = json!([{ "path": "a.md", "status": "ok", "version": 1, "seq": 1 }]);
    assert_eq!(done["results"], ok);

    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "?since=0").await;
    let entry = &page["entries"][0];
    assert_eq!(
        (entry["path"].as_str(), entry["size"].as_u64()),
        (Some("a.md"), Some(5))
    );
    assert_eq!(entry["deleted"], false);
    assert_eq!(page["cursor"], 1);
    let (status, bytes) = get_object(&fx.app, GOOD_TOKEN, b"hello").await;
    assert_eq!(
        (status, bytes.as_slice()),
        (StatusCode::OK, b"hello".as_slice())
    );
}

#[tokio::test]
async fn each_entry_of_a_commit_gets_its_own_answer() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, b"hello").await;
    commit(
        &fx.app,
        GOOD_TOKEN,
        &id,
        json!([upload("a.md", 0, b"hello")]),
    )
    .await;

    let entries = json!([
        upload("a.md", 0, b"hello"),
        upload("b.md", 0, b"never sent"),
        deletion("never.md", 0),
        upload("c.md", 0, b"hello"),
    ]);
    let (_, done) = commit(&fx.app, GOOD_TOKEN, &id, entries).await;
    let results = &done["results"];
    assert_eq!(results[0]["status"], "conflict");
    assert_eq!(results[0]["current"]["version"], 1);
    assert_eq!(results[1]["status"], "missing_object");
    let nothing = json!({ "path": "never.md", "status": "ok", "version": 0, "seq": 0 });
    assert_eq!(results[2], nothing);
    assert_eq!(
        (&results[3]["status"], &results[3]["seq"]),
        (&json!("ok"), &json!(2))
    );
}

#[tokio::test]
async fn a_deletion_shows_in_the_feed_and_the_feed_pages() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, b"hello").await;
    let entries = json!([upload("a.md", 0, b"hello"), upload("b.md", 0, b"hello")]);
    commit(&fx.app, GOOD_TOKEN, &id, entries).await;
    let (_, done) = commit(&fx.app, GOOD_TOKEN, &id, json!([deletion("a.md", 1)])).await;
    assert_eq!(
        (&done["results"][0]["version"], &done["results"][0]["seq"]),
        (&json!(2), &json!(3))
    );

    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "?since=2").await;
    let tomb = &page["entries"][0];
    assert_eq!(
        (&tomb["deleted"], &tomb["sha256"], &tomb["size"]),
        (&json!(true), &Value::Null, &json!(0))
    );
    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "?limit=1").await;
    assert_eq!((&page["more"], &page["cursor"]), (&json!(true), &json!(2)));
    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "?since=3").await;
    assert_eq!((&page["more"], &page["cursor"]), (&json!(false), &json!(3)));
}

#[tokio::test]
async fn a_feed_request_out_of_shape_is_refused() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    for (library, query, status) in [
        ("nope", "", StatusCode::BAD_REQUEST),
        (id.as_str(), "?limit=0", StatusCode::BAD_REQUEST),
        (id.as_str(), "?limit=1001", StatusCode::BAD_REQUEST),
        (id.as_str(), "?since=-1", StatusCode::BAD_REQUEST),
        (UNKNOWN, "", StatusCode::NOT_FOUND),
    ] {
        let (got, _) = changes(&fx.app, GOOD_TOKEN, library, query).await;
        assert_eq!(got, status, "{library} {query}");
    }
}

#[tokio::test]
async fn a_commit_out_of_shape_is_refused_and_lands_nothing() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    let both = json!([{ "path": "a.md", "base_version": 0, "sha256": sha(b"x"), "deleted": true }]);
    let neither = json!([{ "path": "a.md", "base_version": 0 }]);
    for entries in [
        json!([deletion("a.md", 0), deletion("a.md", 0)]),
        both,
        neither,
        json!([deletion("../escape.md", 0)]),
        json!([deletion("/abs.md", 0)]),
        json!([{ "path": "a.md", "base_version": 0, "sha256": "ABC" }]),
        json!(vec![deletion("a.md", 0); 201]),
    ] {
        let (status, body) = commit(&fx.app, GOOD_TOKEN, &id, entries.clone()).await;
        let got = (status, code(&body));
        assert_eq!(
            got,
            (StatusCode::BAD_REQUEST, "INVALID_REQUEST"),
            "{entries}"
        );
    }
    let (status, _) = commit(&fx.app, GOOD_TOKEN, UNKNOWN, json!([])).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "").await;
    assert_eq!(page["entries"], json!([]), "nothing landed");
}
