//! One user never reads or changes another user's notes: not their
//! libraries, files or contents, whatever ids they name.

use super::{
    call, changes, commit, deletion, fixture, get_object, library, put_object, sha, upload,
};
use crate::support::{GOOD_TOKEN, OTHER_TOKEN};
use axum::http::StatusCode;
use serde_json::json;

const SECRET: &[u8] = b"alice's secret";

#[tokio::test]
async fn another_user_sees_none_of_a_users_notes() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, SECRET).await;
    commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 0, SECRET)])).await;

    let (_, all) = call(&fx.app, "GET", "/v1/notes/libraries", OTHER_TOKEN, None).await;
    assert_eq!(all["libraries"], json!([]));
    let (status, _) = changes(&fx.app, OTHER_TOKEN, &id, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        get_object(&fx.app, OTHER_TOKEN, SECRET).await.0,
        StatusCode::NOT_FOUND
    );
    let asked = json!({ "hashes": [sha(SECRET)] });
    let uri = "/v1/notes/objects/missing";
    let (_, missing) = call(&fx.app, "POST", uri, OTHER_TOKEN, Some(asked)).await;
    assert_eq!(missing["missing"], json!([sha(SECRET)]));
}

#[tokio::test]
async fn another_user_changes_none_of_a_users_notes() {
    let fx = fixture().await;
    let id = library(&fx.app, GOOD_TOKEN, "Notes").await;
    put_object(&fx.app, GOOD_TOKEN, SECRET).await;
    commit(&fx.app, GOOD_TOKEN, &id, json!([upload("a.md", 0, SECRET)])).await;

    let (status, _) = commit(&fx.app, OTHER_TOKEN, &id, json!([deletion("a.md", 1)])).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Bob's library of the same name is his own, and his copy of the same
    // bytes lands under his key, not over Alice's.
    let bobs = library(&fx.app, OTHER_TOKEN, "Notes").await;
    assert_ne!(bobs, id);
    assert_eq!(
        put_object(&fx.app, OTHER_TOKEN, SECRET).await.0,
        StatusCode::CREATED
    );
    assert_eq!(fx.blob.kept.lock().unwrap().objects.len(), 2);
    let (status, _) = commit(
        &fx.app,
        OTHER_TOKEN,
        &bobs,
        json!([upload("a.md", 0, SECRET)]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, page) = changes(&fx.app, GOOD_TOKEN, &id, "").await;
    let entry = &page["entries"][0];
    assert_eq!(
        (&entry["version"], &entry["deleted"]),
        (&json!(1), &json!(false))
    );
    let (status, bytes) = get_object(&fx.app, GOOD_TOKEN, SECRET).await;
    assert_eq!((status, bytes.as_slice()), (StatusCode::OK, SECRET));
}
