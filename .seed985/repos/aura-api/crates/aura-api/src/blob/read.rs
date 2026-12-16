//! Reading Blob's answers: bodies with a bound, and refusals as their
//! status and error code only.

use super::{failed, BlobError};

/// The largest error body read for its code.
const ERROR_LIMIT: usize = 16 * 1024;

/// `response`'s body, or `None` when it is longer than `limit` (by its
/// `Content-Length` or as it is read).
///
/// # Errors
/// [`BlobError::Timeout`] or [`BlobError::Request`] when reading fails.
pub(super) async fn read_bounded(
    request: &'static str,
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Option<Vec<u8>>, BlobError> {
    let declared = response.content_length().unwrap_or(0);
    if usize::try_from(declared)
        .ok()
        .is_none_or(|declared| declared > limit)
    {
        return Ok(None);
    }
    let mut body = Vec::with_capacity(usize::try_from(declared).unwrap_or(0));
    while let Some(chunk) = response.chunk().await.map_err(|e| failed(request, &e))? {
        if chunk.len() > limit - body.len() {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

/// Why Vercel turned a request away: its status and, when the body is
/// Vercel's error JSON, its error code. Never the body itself.
pub(super) async fn rejected(request: &'static str, response: reqwest::Response) -> BlobError {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: String,
    }
    let status = response.status().as_u16();
    let body = read_bounded(request, response, ERROR_LIMIT)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let code = serde_json::from_slice::<Body>(&body)
        .ok()
        .map(|body| body.error.code)
        .filter(|code| is_error_code(code));
    BlobError::Rejected {
        request,
        status,
        code,
    }
}

/// Whether `code` reads as one of Vercel's error codes, so it can be
/// logged: a short word of letters, digits, `_` and `-`.
pub(super) fn is_error_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
