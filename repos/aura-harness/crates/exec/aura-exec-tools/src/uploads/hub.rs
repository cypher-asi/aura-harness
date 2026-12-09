//! The hub's attachment storage, reached over HTTP: the gateway's
//! `/v1/attachments/<upload id>/<name>` endpoints (`AURA_GATEWAY_URL`),
//! which keep each upload in the hub's private Vercel Blob store.
//!
//! ## Invariants
//!
//! - This side never holds a Blob credential. It sends the user's sign-in
//!   (a zOS JWT) and the bytes; the hub uses the store's read-write token,
//!   which only the hub's environment has.
//! - Requests go to the configured base URL only: redirects are refused,
//!   and no URL from a response or a record is ever followed.
//! - Errors carry the HTTP status and the hub's error code, never a
//!   response body or the sign-in token.
//!
//! ## Failure modes
//!
//! [`HubUnavailable`] says the hub can't keep attachments right now (no
//! sign-in, no Blob token on the hub, a hub without the endpoints, no
//! connection); the caller keeps its local copy. Any other refusal is
//! [`UploadError::HubRejected`].

use super::{check_limits, AttachmentRef, AttachmentSize, UploadError, IO_TIMEOUT};
use reqwest::{header, redirect, Client, StatusCode, Url};
use std::sync::Arc;

/// Gives the sign-in the hub takes (a zOS JWT), or `None` when signed
/// out. Called on the blocking pool for each request, so a sign-in made
/// or renewed while the app runs is used at once.
pub type TokenSource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// The hub's error code for a hub with no Blob token.
const NOT_CONFIGURED: &str = "BLOB_NOT_CONFIGURED";

/// Largest hub answer read besides an attachment's bytes.
const MAX_ANSWER_BYTES: usize = 16 * 1024;

/// Why the hub can't keep attachments now. The upload stays on this
/// computer; nothing is wrong with the attachment itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HubUnavailable {
    /// No zOS sign-in to send
    #[error("you are not signed in to zOS, so the hub can't store attachments")]
    SignedOut,
    /// The hub turned the sign-in away
    #[error("the hub refused the sign-in (HTTP 401); sign in to zOS again")]
    SignInRefused,
    /// The hub has no `BLOB_READ_WRITE_TOKEN`
    #[error("the hub has no Vercel Blob token (BLOB_READ_WRITE_TOKEN) configured")]
    NotConfigured,
    /// The hub answers without the attachment endpoints (an older build)
    #[error("the hub at AURA_GATEWAY_URL doesn't store attachments yet (it needs an update)")]
    Unsupported,
    /// The hub could not be reached or did not answer in time
    #[error("the hub could not be reached")]
    Unreachable,
}

/// Client of the hub's attachment endpoints. Cheap to clone: clones
/// share one connection pool.
#[derive(Clone)]
pub struct HubUploads(Arc<Connection>);

struct Connection {
    client: Client,
    base: Url,
    token: TokenSource,
}

impl std::fmt::Debug for HubUploads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubUploads")
            .field("base", &self.0.base.as_str())
            .finish_non_exhaustive()
    }
}

impl HubUploads {
    /// A client of the hub at `base` (the gateway's base URL), signing in
    /// with what `token` gives.
    ///
    /// # Errors
    /// [`UploadError::Hub`] when `base` is not an `http` or `https` URL or
    /// the HTTP client can't be built.
    pub fn new(base: &str, token: TokenSource) -> Result<Self, UploadError> {
        let base = Url::parse(base.trim()).map_err(|_| UploadError::Hub("invalid hub URL"))?;
        if !matches!(base.scheme(), "http" | "https") || base.cannot_be_a_base() {
            return Err(UploadError::Hub("invalid hub URL"));
        }
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(IO_TIMEOUT)
            .build()
            .map_err(|_| UploadError::Hub("could not initialize the hub client"))?;
        Ok(Self(Arc::new(Connection {
            client,
            base,
            token,
        })))
    }

    /// The hub's base URL.
    #[must_use]
    pub fn base(&self) -> &str {
        self.0.base.as_str()
    }

    /// Store `bytes` as `r` on the hub. The hub never replaces an object.
    pub(super) async fn put(&self, r: &AttachmentRef, bytes: &[u8]) -> Result<(), UploadError> {
        validate(r)?;
        if bytes.len() as u64 != r.bytes {
            return Err(UploadError::Hub("original size mismatch"));
        }
        let media_type = header::HeaderValue::from_str(&r.media_type)
            .map_err(|_| UploadError::Hub("media type is not a valid header value"))?;
        let response = self
            .0
            .client
            .put(self.url(r)?)
            .query(&[("kind", r.kind.word())])
            .header(header::AUTHORIZATION, self.bearer().await?)
            .header(header::CONTENT_TYPE, media_type)
            .body(bytes.to_vec())
            .send()
            .await
            .map_err(|_| HubUnavailable::Unreachable)?;
        if !response.status().is_success() {
            return Err(refusal("upload", response).await);
        }
        check_receipt(r, response).await
    }

    /// The bytes of `r` on the hub, or `None` when the hub has no such
    /// object.
    pub(super) async fn get(&self, r: &AttachmentRef) -> Result<Option<Vec<u8>>, UploadError> {
        validate(r)?;
        let mut response = self
            .0
            .client
            .get(self.url(r)?)
            .header(header::AUTHORIZATION, self.bearer().await?)
            .send()
            .await
            .map_err(|_| HubUnavailable::Unreachable)?;
        match response.status() {
            StatusCode::OK => (),
            StatusCode::NOT_FOUND if is_missing_object(&mut response).await => return Ok(None),
            _ => return Err(refusal("download", response).await),
        }
        let mismatch = || UploadError::Hub("original size mismatch");
        if response.content_length().is_some_and(|len| len != r.bytes) {
            return Err(mismatch());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| HubUnavailable::Unreachable)?
        {
            if bytes.len() as u64 + chunk.len() as u64 > r.bytes {
                return Err(mismatch());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() as u64 != r.bytes {
            return Err(mismatch());
        }
        Ok(Some(bytes))
    }

    /// `<base>/v1/attachments/<upload id>/<name>`, each part one escaped
    /// path segment.
    fn url(&self, r: &AttachmentRef) -> Result<Url, UploadError> {
        let mut url = self.0.base.clone();
        url.path_segments_mut()
            .map_err(|_| UploadError::Hub("invalid hub URL"))?
            .pop_if_empty()
            .extend(["v1", "attachments", r.upload_id.as_str(), &r.name]);
        Ok(url)
    }

    /// The `Authorization` header for the current sign-in.
    async fn bearer(&self) -> Result<header::HeaderValue, UploadError> {
        let source = Arc::clone(&self.0.token);
        let token = tokio::time::timeout(IO_TIMEOUT, tokio::task::spawn_blocking(move || source()))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .filter(|token| !token.trim().is_empty())
            .ok_or(HubUnavailable::SignedOut)?;
        let mut value = header::HeaderValue::from_str(&format!("Bearer {}", token.trim()))
            .map_err(|_| HubUnavailable::SignInRefused)?;
        value.set_sensitive(true);
        Ok(value)
    }
}

/// Whether a `404` names a missing object, as the hub says it, rather
/// than a hub without the route.
async fn is_missing_object(response: &mut reqwest::Response) -> bool {
    error_code(&read_answer(response).await).as_deref() == Some("NOT_FOUND")
}

/// What the hub's refusal of `request` means.
async fn refusal(request: &'static str, mut response: reqwest::Response) -> UploadError {
    let status = response.status();
    let code = error_code(&read_answer(&mut response).await);
    match (status, code.as_deref()) {
        (StatusCode::UNAUTHORIZED, _) => HubUnavailable::SignInRefused.into(),
        (StatusCode::SERVICE_UNAVAILABLE, Some(NOT_CONFIGURED)) => {
            HubUnavailable::NotConfigured.into()
        }
        // A hub that predates the endpoints answers its router's bare 404 or 405.
        (StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED, None) => {
            HubUnavailable::Unsupported.into()
        }
        _ => UploadError::HubRejected {
            request,
            status: status.as_u16(),
            code,
        },
    }
}

/// Check the hub's `201` names `r`'s size, when it says one.
async fn check_receipt(
    r: &AttachmentRef,
    mut response: reqwest::Response,
) -> Result<(), UploadError> {
    #[derive(serde::Deserialize)]
    struct Receipt {
        bytes: Option<u64>,
    }
    let body = read_answer(&mut response).await;
    let receipt: Receipt =
        serde_json::from_slice(&body).map_err(|_| UploadError::Hub("invalid upload answer"))?;
    match receipt.bytes {
        Some(bytes) if bytes != r.bytes => Err(UploadError::Hub("the hub stored another size")),
        _ => Ok(()),
    }
}

/// Up to [`MAX_ANSWER_BYTES`] of `response`'s body.
async fn read_answer(response: &mut reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    body
}

/// The hub's error code in `body` (`{"error":{"code":..}}`), when it
/// reads as one: a short word of letters, digits, `_` and `-`.
fn error_code(body: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: String,
    }
    serde_json::from_slice::<Body>(body)
        .ok()
        .map(|body| body.error.code)
        .filter(|code| {
            !code.is_empty()
                && code.len() <= 64
                && code
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        })
}

fn validate(r: &AttachmentRef) -> Result<(), UploadError> {
    check_limits(&[AttachmentSize {
        kind: r.kind,
        name: &r.name,
        bytes: r.bytes,
    }])?;
    Ok(())
}

#[cfg(test)]
mod tests;
