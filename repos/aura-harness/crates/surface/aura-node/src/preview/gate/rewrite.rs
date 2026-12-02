//! What a preview gate changes on the way through, so a dev server sees
//! a local request and the browser a public answer:
//!
//! - our token is taken off (the `aura_preview` cookie, a matching bearer
//!   token, `X-Aura-Preview`), so the app never sees it;
//! - `Host`, and a same-origin `Origin` and `Referer`, read
//!   `localhost:<port>`, which a dev server's host check (Vite's
//!   `allowedHosts`) accepts, with `X-Forwarded-Host` and
//!   `X-Forwarded-Proto` saying where the request came from;
//! - a `Location` back to `localhost:<port>` points at the public origin.

use aura_core_protocol::cloud::PREVIEW_TOKEN_PARAM;
use axum::http::{header, HeaderMap, HeaderValue};

use super::auth;

/// Rewrite `headers` of a request to `public_host` for the app on
/// `port`, taking off the token hashed to `hash`.
pub(super) fn request_headers(
    headers: &mut HeaderMap,
    public_host: Option<&str>,
    port: u16,
    hash: &blake3::Hash,
) {
    strip_cookie(headers);
    if auth::bearer_token(headers).is_some_and(|token| auth::matches(token, hash)) {
        headers.remove(header::AUTHORIZATION);
    }
    headers.remove("x-aura-preview");
    let local = format!("localhost:{port}");
    if let Ok(value) = HeaderValue::from_str(&local) {
        headers.insert(header::HOST, value);
    }
    let Some(public) = public_host else {
        return;
    };
    let public_origin = format!("https://{public}");
    let local_origin = format!("http://{local}");
    for name in [header::ORIGIN, header::REFERER] {
        let rewritten = headers
            .get(&name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix(&public_origin))
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .and_then(|rest| HeaderValue::from_str(&format!("{local_origin}{rest}")).ok());
        if let Some(value) = rewritten {
            headers.insert(name, value);
        }
    }
    if let Ok(value) = HeaderValue::from_str(public) {
        headers.insert("x-forwarded-host", value);
    }
    headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
}

/// Take the `aura_preview` cookie out of every `Cookie` header, dropping
/// a header left empty.
fn strip_cookie(headers: &mut HeaderMap) {
    let kept: Vec<String> = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .map(str::trim)
                .filter(|pair| {
                    pair.split_once('=')
                        .is_none_or(|(name, _)| name != PREVIEW_TOKEN_PARAM)
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|value| !value.is_empty())
        .collect();
    headers.remove(header::COOKIE);
    for value in kept {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.append(header::COOKIE, value);
        }
    }
}

/// Point a response's `Location` back at `localhost:<port>` (or
/// `127.0.0.1`) to `public_host` instead.
pub(super) fn response_headers(headers: &mut HeaderMap, public_host: Option<&str>, port: u16) {
    let Some(public) = public_host else {
        return;
    };
    let rewritten = headers
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|location| {
            [
                format!("http://localhost:{port}"),
                format!("http://127.0.0.1:{port}"),
            ]
            .iter()
            .find_map(|local| location.strip_prefix(local.as_str()))
            .filter(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
            .map(|rest| format!("https://{public}{rest}"))
        })
        .and_then(|location| HeaderValue::from_str(&location).ok());
    if let Some(value) = rewritten {
        headers.insert(header::LOCATION, value);
    }
}
