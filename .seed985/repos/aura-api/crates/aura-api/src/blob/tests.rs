use super::read::is_error_code;
use super::*;
use crate::config::Secret;

const TOKEN: &str = "vercel_blob_rw_Store01_t0p-s3cret";

fn config() -> BlobConfig {
    BlobConfig {
        read_write_token: Secret::new(TOKEN),
        store_id: "Store01".to_string(),
        timeout: Duration::from_secs(5),
    }
}

#[test]
fn the_production_store_is_the_tokens_private_host() {
    let store = BlobStore::new(&config()).unwrap();
    assert_eq!(store.api.as_str(), API_URL);
    assert_eq!(
        store.object_url("uploads/abc/1-2/a.png").as_str(),
        "https://store01.private.blob.vercel-storage.com/uploads/abc/1-2/a.png"
    );
}

#[test]
fn object_urls_encode_each_segment() {
    let store = BlobStore::with_urls(
        &config(),
        "http://127.0.0.1:1/api/blob/",
        "http://127.0.0.1:1",
    )
    .unwrap();
    assert_eq!(
        store.object_url("uploads/abc/1-2/a #%?.txt").as_str(),
        "http://127.0.0.1:1/uploads/abc/1-2/a%20%23%25%3F.txt"
    );
}

#[test]
fn the_token_never_shows() {
    let store = BlobStore::new(&config()).unwrap();
    assert!(store.auth.is_sensitive());
    let shown = format!("{store:?}");
    assert!(!shown.contains("t0p-s3cret"), "{shown}");
}

#[test]
fn a_bad_url_is_a_setup_error() {
    for (api, origin) in [
        ("not a url", "http://127.0.0.1:1/"),
        ("http://127.0.0.1:1/api/blob/", "mailto:someone"),
    ] {
        let err = BlobStore::with_urls(&config(), api, origin).unwrap_err();
        assert!(matches!(err, BlobError::Setup(_)), "{api} {origin}: {err}");
    }
}

#[test]
fn a_refusal_shows_its_status_and_code_only() {
    let err = BlobError::Rejected {
        request: "PUT",
        status: 403,
        code: Some("forbidden".to_string()),
    };
    assert_eq!(
        err.to_string(),
        "Blob refused the PUT (HTTP 403, code forbidden)"
    );
}

#[test]
fn only_word_like_error_codes_are_kept() {
    assert!(is_error_code("store_suspended"));
    assert!(is_error_code("not-found-1"));
    for bad in ["", "a b", "bearer:x", "é", &"a".repeat(65)] {
        assert!(!is_error_code(bad), "{bad}");
    }
}
