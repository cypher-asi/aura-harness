use super::*;

#[test]
fn bearer_reads_only_a_non_empty_bearer_token() {
    for (header_value, expected) in [
        (Some("Bearer abc"), Some("abc")),
        (Some("Bearer   "), None),
        (Some("Basic abc"), None),
        (Some("bearer abc"), None),
        (None, None),
    ] {
        let mut request = axum::http::Request::builder();
        if let Some(value) = header_value {
            request = request.header(header::AUTHORIZATION, value);
        }
        let (parts, ()) = request.body(()).unwrap().into_parts();
        assert_eq!(bearer(&parts), expected, "{header_value:?}");
    }
}
