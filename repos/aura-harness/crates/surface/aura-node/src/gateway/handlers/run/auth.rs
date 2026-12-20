use axum::http::HeaderMap;
pub(super) fn resolve_run_auth_token(
    body_auth_jwt: Option<String>,
    headers: &HeaderMap,
    require_auth: bool,
) -> Option<String> {
    body_auth_jwt.or_else(|| {
        if require_auth {
            return None;
        }
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(String::from)
    })
}
