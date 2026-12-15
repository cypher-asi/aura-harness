//! Note contents: hashes checked, empty contents, the file limit, the
//! quota, and the sweep of contents no note uses.

use super::{commit, fixture, fixture_with, get_object, library, put_object, sha, upload};
use crate::support::{GOOD_TOKEN, USER};
use aura_api::accounts::Accounts;
use aura_api::auth::ZosUserId;
use aura_api::notes::{object_key, Notes, Sha256, QUOTA_BYTES};
use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn contents_must_hash_to_their_name() {
    let fx = fixture().await;
    let uri = format!("/v1/notes/objects/{}", sha(b"x"));
    let (status, _, body) =
        super::send(&fx.app, "PUT", &uri, Some(GOOD_TOKEN), Some(b"y".to_vec())).await;
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        (status, super::code(&body)),
        (StatusCode::BAD_REQUEST, "HASH_MISMATCH")
    );
    let (status, _, _) = super::send(
        &fx.app,
        "GET",
        "/v1/notes/objects/zz",
        Some(GOOD_TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(fx.blob.kept.lock().unwrap().objects.is_empty());
}

#[tokio::test]
async fn empty_contents_need_no_blob_and_others_need_one() {
    let fx = fixture_with(aura_api::uploads::FILE_LIMIT, false).await;
    assert_eq!(
        put_object(&fx.app, GOOD_TOKEN, b"").await.0,
        StatusCode::CREATED
    );
    let (status, bytes) = get_object(&fx.app, GOOD_TOKEN, b"").await;
    assert_eq!((status, bytes.len()), (StatusCode::OK, 0));
    let refused = put_object(&fx.app, GOOD_TOKEN, b"x").await;
    assert_eq!(
        refused,
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "NOTES_UNAVAILABLE".to_string()
        )
    );
}

#[tokio::test]
async fn contents_over_the_file_limit_are_refused() {
    let fx = fixture_with(8, true).await;
    let refused = put_object(&fx.app, GOOD_TOKEN, b"nine byte").await;
    assert_eq!(
        refused,
        (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE".to_string())
    );
    assert_eq!(
        put_object(&fx.app, GOOD_TOKEN, b"eight by").await.0,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn contents_past_the_quota_are_refused() {
    let fx = fixture().await;
    // The user already keeps all but 3 bytes of their quota.
    let user = ZosUserId::new(USER).unwrap();
    let tenant = fx.accounts.sign_in(&user).await.unwrap();
    let filler = Sha256::of(b"filler");
    fx.notes
        .touch(tenant, &filler, QUOTA_BYTES - 3)
        .await
        .unwrap();
    fx.notes.mark_stored(tenant, &filler).await.unwrap();
    assert_eq!(
        put_object(&fx.app, GOOD_TOKEN, b"abc").await.0,
        StatusCode::CREATED
    );
    let refused = put_object(&fx.app, GOOD_TOKEN, b"d").await;
    assert_eq!(
        refused,
        (StatusCode::PAYLOAD_TOO_LARGE, "QUOTA_EXCEEDED".to_string())
    );
}

#[tokio::test]
async fn contents_no_note_uses_are_swept_from_blob_after_a_commit() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, b"v1").await;
    commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 0, b"v1")])).await;
    put_object(&fx.app, GOOD_TOKEN, b"v2").await;
    commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 1, b"v2")])).await;

    let user = ZosUserId::new(USER).unwrap();
    let old = format!("/{}", object_key(&user, &sha(b"v1")));
    {
        let kept = fx.blob.kept.lock().unwrap();
        assert_eq!(kept.deleted, std::slice::from_ref(&old));
        assert!(!kept.objects.contains_key(&old));
    }
    assert_eq!(
        get_object(&fx.app, GOOD_TOKEN, b"v1").await.0,
        StatusCode::NOT_FOUND
    );
    let (status, bytes) = get_object(&fx.app, GOOD_TOKEN, b"v2").await;
    assert_eq!(
        (status, bytes.as_slice()),
        (StatusCode::OK, b"v2".as_slice())
    );
}

#[tokio::test]
async fn contents_a_failed_sweep_was_removing_read_as_missing_until_sent_again() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, b"v1").await;
    commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 0, b"v1")])).await;
    put_object(&fx.app, GOOD_TOKEN, b"v2").await;
    fx.blob.kept.lock().unwrap().fail_deletes = true;
    let (status, _) = commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 1, b"v2")])).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a failed sweep never fails the commit"
    );

    let asked = json!({ "hashes": [sha(b"v1")] });
    let uri = "/v1/notes/objects/missing";
    let (_, missing) = super::call(&fx.app, "POST", uri, GOOD_TOKEN, Some(asked)).await;
    assert_eq!(missing["missing"], json!([sha(b"v1")]));
    let (_, done) = commit(&fx.app, GOOD_TOKEN, &id, json!([upload("b.md", 0, b"v1")])).await;
    assert_eq!(done["results"][0]["status"], "missing_object");
    assert_eq!(
        put_object(&fx.app, GOOD_TOKEN, b"v1").await.0,
        StatusCode::CREATED
    );
    let (_, done) = commit(&fx.app, GOOD_TOKEN, &id, json!([upload("b.md", 0, b"v1")])).await;
    assert_eq!(done["results"][0]["status"], "ok");
}
