//! The durable copy of each upload, kept by aura-api (`repos/aura-api`,
//! `PUT` and `GET /v1/uploads/{upload id}/{name}`). aura-api holds the
//! Vercel Blob token and keeps each user's uploads apart; the app holds
//! no Blob token and signs its calls with the signed-in user's ZID token.
//!
//! ## Invariants
//!
//! - The bearer token is read from [`SignIn`] for each call, never kept,
//!   and sent as a sensitive header. No error or log carries it, the
//!   bytes, or a response body: only statuses and aura-api's error code
//!   and message, which are its own words.
//! - Redirects are never followed, so the token can't be led elsewhere.
//! - Every call is bounded by [`API_TIMEOUT`] (and [`CONNECT_TIMEOUT`] to
//!   connect); a body read back is bounded by the size its reference has.

use super::{check_limits, AttachmentRef, AttachmentSize, UploadError};
use aura_core_types::attachments::AttachmentKind;
use reqwest::{header, redirect, Client, StatusCode, Url};
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

/// Longest one call to aura-api may take: one request of at most 4 MiB
/// (a small upload, or one part of a large one).
pub const API_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest connecting to aura-api may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Largest response body read for a receipt or an error.
const MAX_SMALL_BODY: usize = 16 * 1024;

/// The image types aura-api takes as images; any other attachment goes
/// as `application/octet-stream`.
const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Who is signed in: the bearer token aura-api is called with.
#[async_trait::async_trait]
pub trait SignIn: Send + Sync + 'static {
    /// The signed-in user's ZID access token, renewed when it is about to
    /// expire, or `None` when nobody is signed in.
    async fn bearer(&self) -> Option<Zeroizing<String>>;
}

/// aura-api's uploads routes, signed in through a [`SignIn`]. Cheap to
/// clone, and one pointer wide: clones share one connection pool.
#[derive(Clone)]
pub struct UploadApi(Arc<Inner>);

struct Inner {
    client: Client,
    origin: Url,
    sign_in: Arc<dyn SignIn>,
}

impl std::fmt::Debug for UploadApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadApi")
            .field("origin", &self.0.origin.as_str())
            .finish_non_exhaustive()
    }
}

/// What a call did when nobody may be signed in.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Signed<T> {
    /// The call was made, with this answer.
    Done(T),
    /// Nobody is signed in, so no call was made.
    NotSignedIn,
}

impl UploadApi {
    /// aura-api at `origin` (`https://host[:port]`, or `http` for
    /// localhost), signed in through `sign_in`.
    ///
    /// # Errors
    /// [`UploadError::Api`] for an origin that isn't one, or a client that
    /// can't be built.
    pub fn new(origin: &str, sign_in: Arc<dyn SignIn>) -> Result<Self, UploadError> {
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(API_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| UploadError::Api("could not build the aura-api client"))?;
        Ok(Self(Arc::new(Inner {
            client,
            origin: parse_origin(origin)?,
            sign_in,
        })))
    }

    /// aura-api's origin, as errors name it.
    #[must_use]
    pub fn origin(&self) -> &str {
        self.0.origin.as_str().trim_end_matches('/')
    }

    /// Put `bytes` as `reference`'s durable copy.
    pub(super) async fn put(
        &self,
        reference: &AttachmentRef,
        bytes: &[u8],
    ) -> Result<Signed<()>, UploadError> {
        validate(reference)?;
        if bytes.len() as u64 != reference.bytes {
            return Err(UploadError::Api("original size mismatch"));
        }
        let Some(auth) = self.authorization().await? else {
            return Ok(Signed::NotSignedIn);
        };
        let response = self
            .0
            .client
            .put(self.object_url(reference)?)
            .header(header::AUTHORIZATION, auth.clone())
            .header(header::CONTENT_TYPE, content_type(reference))
            .body(bytes.to_vec())
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let upload_request_id = request_id(response.headers(), &auth);
            drop(response);
            let probe = self.session_probe(auth).await;
            tracing::warn!(
                upload_status = 401_u16,
                upload_request_id = ?upload_request_id,
                me_status = probe.status,
                me_request_id = ?probe.request_id,
                classification = probe.classification(),
                "attachment upload session diagnostic"
            );
            return Err(UploadError::ApiUnauthorized);
        }
        if !response.status().is_success() {
            return Err(rejected("upload", response).await);
        }
        check_receipt(reference, response).await?;
        Ok(Signed::Done(()))
    }

    // Never ask SignIn again: it may refresh or switch accounts between calls.
    async fn session_probe(&self, auth: header::HeaderValue) -> SessionProbe {
        let mut url = self.0.origin.clone();
        url.set_path("/v1/me");
        let response = self
            .0
            .client
            .get(url)
            .header(header::AUTHORIZATION, auth.clone())
            .timeout(Duration::from_secs(2))
            .send()
            .await;
        // Neither the account body nor transport errors belong in diagnostics.
        match response {
            Ok(response) => SessionProbe {
                status: Some(response.status().as_u16()),
                request_id: request_id(response.headers(), &auth),
            },
            Err(_) => SessionProbe {
                status: None,
                request_id: None,
            },
        }
    }

    /// `reference`'s durable copy, or `None` when aura-api has none.
    pub(super) async fn get(
        &self,
        reference: &AttachmentRef,
    ) -> Result<Signed<Option<Vec<u8>>>, UploadError> {
        validate(reference)?;
        let Some(auth) = self.authorization().await? else {
            return Ok(Signed::NotSignedIn);
        };
        let response = self
            .0
            .client
            .get(self.object_url(reference)?)
            .header(header::AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        match response.status() {
            StatusCode::NOT_FOUND => Ok(Signed::Done(None)),
            StatusCode::OK => read_exact(reference, response)
                .await
                .map(|bytes| Signed::Done(Some(bytes))),
            _ => Err(rejected("download", response).await),
        }
    }

    /// The `Authorization` header for the user signed in now, if anyone is.
    async fn authorization(&self) -> Result<Option<header::HeaderValue>, UploadError> {
        let token = self.0.sign_in.bearer().await;
        let Some(token) = token.filter(|token| !token.trim().is_empty()) else {
            return Ok(None);
        };
        let value = Zeroizing::new(format!("Bearer {}", token.trim()));
        let mut header = header::HeaderValue::from_str(&value)
            .map_err(|_| UploadError::Api("the ZID token can't be sent as a header"))?;
        header.set_sensitive(true);
        Ok(Some(header))
    }

    fn object_url(&self, reference: &AttachmentRef) -> Result<Url, UploadError> {
        self.upload_url(reference, &[])
    }

    /// `/v1/uploads/<upload id>/<name>`, followed by `tail`'s segments.
    fn upload_url(&self, reference: &AttachmentRef, tail: &[&str]) -> Result<Url, UploadError> {
        let mut url = self.0.origin.clone();
        url.path_segments_mut()
            .map_err(|_| UploadError::Api("invalid aura-api URL"))?
            .clear()
            .extend([
                "v1",
                "uploads",
                reference.upload_id.as_str(),
                &reference.name,
            ])
            .extend(tail);
        Ok(url)
    }

    fn unreachable(&self, error: &reqwest::Error) -> UploadError {
        let origin = self.origin().to_string();
        if error.is_timeout() {
            UploadError::ApiTimedOut {
                origin,
                secs: API_TIMEOUT.as_secs(),
            }
        } else {
            UploadError::ApiUnreachable { origin }
        }
    }
}

#[derive(Debug)]
struct SessionProbe {
    status: Option<u16>,
    request_id: Option<uuid::Uuid>,
}

impl SessionProbe {
    fn classification(&self) -> &'static str {
        match self.status {
            Some(401) => "shared_session_rejection",
            Some(200..=299) => "upload_specific",
            _ => "inconclusive",
        }
    }
}

// Treat even correlation headers as untrusted. Only retain a single UUID,
// never free text or an echoed bearer (including a UUID-shaped token).
fn request_id(headers: &header::HeaderMap, auth: &header::HeaderValue) -> Option<uuid::Uuid> {
    let mut ids = headers.get_all("x-request-id").iter();
    let raw = ids.next()?.to_str().ok()?;
    if ids.next().is_some() || raw.len() != 36 {
        return None;
    }
    let id = uuid::Uuid::parse_str(raw).ok()?;
    let token = auth.to_str().ok()?.strip_prefix("Bearer ")?;
    if token.contains(raw) || uuid::Uuid::parse_str(token).ok() == Some(id) {
        return None;
    }
    Some(id)
}

/// `raw` as an origin: `https`, or `http` on a loopback host, with no
/// user, password, query or fragment. A path is dropped.
fn parse_origin(raw: &str) -> Result<Url, UploadError> {
    let invalid = UploadError::Api(
        "AURA_API_URL must be an https origin (http only for localhost), like https://aura-api.example.com",
    );
    let url = Url::parse(raw.trim()).map_err(|_| UploadError::Api("AURA_API_URL is not a URL"))?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (loopback && url.scheme() == "http");
    if !scheme_ok
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid);
    }
    Url::parse(&url.origin().ascii_serialization()).map_err(|_| invalid)
}

/// The `Content-Type` aura-api takes `reference` as: its image type for
/// an image of one of [`IMAGE_TYPES`], else `application/octet-stream`.
fn content_type(reference: &AttachmentRef) -> &str {
    let media = reference.media_type.as_str();
    let image = reference.kind == AttachmentKind::Image
        && IMAGE_TYPES.iter().any(|t| t.eq_ignore_ascii_case(media));
    if image {
        media
    } else {
        "application/octet-stream"
    }
}

/// Check aura-api's receipt names the bytes it was sent.
async fn check_receipt(
    reference: &AttachmentRef,
    response: reqwest::Response,
) -> Result<(), UploadError> {
    #[derive(serde::Deserialize)]
    struct Receipt {
        bytes: u64,
    }
    let invalid = UploadError::Api("invalid upload receipt");
    let body = read_small(response)
        .await
        .ok_or(UploadError::Api("the upload receipt could not be read"))?;
    match serde_json::from_slice::<Receipt>(&body) {
        Ok(receipt) if receipt.bytes == reference.bytes => Ok(()),
        _ => Err(invalid),
    }
}

/// The body of `response`, which must be exactly `reference.bytes` long.
async fn read_exact(
    reference: &AttachmentRef,
    mut response: reqwest::Response,
) -> Result<Vec<u8>, UploadError> {
    let mismatch = || UploadError::Api("original size mismatch");
    if response
        .content_length()
        .is_some_and(|len| len != reference.bytes)
    {
        return Err(mismatch());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| UploadError::Api("the download broke off"))?
    {
        if bytes.len() as u64 + chunk.len() as u64 > reference.bytes {
            return Err(mismatch());
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() as u64 != reference.bytes {
        return Err(mismatch());
    }
    Ok(bytes)
}

/// At most [`MAX_SMALL_BODY`] of `response`'s body; `None` past it or
/// when it can't be read.
async fn read_small(mut response: reqwest::Response) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_SMALL_BODY {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Why aura-api turned `request` away: 401 as [`UploadError::ApiUnauthorized`],
/// else its status with its error code and message when it gave them.
async fn rejected(request: &'static str, response: reqwest::Response) -> UploadError {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: String,
        message: Option<String>,
    }
    let status = response.status().as_u16();
    if status == StatusCode::UNAUTHORIZED.as_u16() {
        return UploadError::ApiUnauthorized;
    }
    let detail = read_small(response)
        .await
        .and_then(|body| serde_json::from_slice::<Body>(&body).ok())
        .map(|body| body.error);
    let code = detail
        .as_ref()
        .map(|d| d.code.clone())
        .filter(|code| is_error_code(code));
    let message = detail
        .and_then(|d| d.message)
        .map(|m| shown_message(&m))
        .filter(|m| !m.is_empty());
    UploadError::ApiRejected {
        request,
        status,
        code,
        message,
    }
}

/// Whether `code` reads as one of aura-api's error codes, so it can be
/// shown: a short word of letters, digits and `_`.
fn is_error_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// aura-api's message as shown: one line, no control characters, at most
/// 200 characters.
fn shown_message(message: &str) -> String {
    message
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_string()
}

fn validate(reference: &AttachmentRef) -> Result<(), UploadError> {
    check_limits(&[AttachmentSize {
        kind: reference.kind,
        name: &reference.name,
        bytes: reference.bytes,
    }])?;
    Ok(())
}

mod media;
mod parts;

pub use media::{PublishedMedia, MAX_MEDIA_BYTES, PART_BYTES};

#[cfg(test)]
mod tests;
