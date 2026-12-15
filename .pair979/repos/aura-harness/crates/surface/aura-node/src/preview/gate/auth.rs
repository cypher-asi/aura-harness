//! Who may pass a preview gate: a request carrying the link's token, in
//! the `aura_preview` query parameter, cookie or `X-Aura-Preview` header,
//! or as `Authorization: Bearer <token>`.
//!
//! Only the token's blake3 hash is kept; a candidate is hashed and the
//! hashes compared (`blake3::Hash` equality is constant-time).

use aura_core_protocol::cloud::PREVIEW_TOKEN_PARAM;
use axum::http::{header, HeaderMap};

/// What a request may do.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// No valid token: refused before the app sees it.
    Denied,
    /// A valid cookie or header.
    Granted,
    /// A valid token in the query, given back to set as a cookie.
    FromQuery(String),
}

/// Whether `candidate` is the token hashed to `hash`.
pub(super) fn matches(candidate: &str, hash: &blake3::Hash) -> bool {
    blake3::hash(candidate.as_bytes()) == *hash
}

/// The `aura_preview` value of `query`.
pub(super) fn query_token(query: Option<&str>) -> Option<&str> {
    query?.split('&').find_map(|pair| {
        pair.strip_prefix(PREVIEW_TOKEN_PARAM)
            .and_then(|rest| rest.strip_prefix('='))
    })
}

/// `query` without its `aura_preview` parameter; `None` when nothing is
/// left.
pub(super) fn strip_query_token(query: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = query?
        .split('&')
        .filter(|pair| {
            !pair.is_empty()
                && *pair != PREVIEW_TOKEN_PARAM
                && !pair.starts_with(&format!("{PREVIEW_TOKEN_PARAM}="))
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

/// The values of the `aura_preview` cookies `headers` carry.
pub(super) fn cookie_tokens(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == PREVIEW_TOKEN_PARAM).then_some(value)
        })
}

/// The bearer token of `headers`, if any.
pub(super) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// The `X-Aura-Preview` header of `headers`, if any.
pub(super) fn header_token(headers: &HeaderMap) -> Option<&str> {
    headers.get("x-aura-preview")?.to_str().ok()
}

/// What a request with `headers` and `query` may do at the gate whose
/// token hashes to `hash`.
pub(super) fn check(headers: &HeaderMap, query: Option<&str>, hash: &blake3::Hash) -> Access {
    if let Some(token) = query_token(query).filter(|token| matches(token, hash)) {
        return Access::FromQuery(token.to_string());
    }
    let granted = cookie_tokens(headers).any(|token| matches(token, hash))
        || bearer_token(headers).is_some_and(|token| matches(token, hash))
        || header_token(headers).is_some_and(|token| matches(token, hash));
    if granted {
        Access::Granted
    } else {
        Access::Denied
    }
}
