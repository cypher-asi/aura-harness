//! Server-side Vercel Blob transport for the gateway's private store.
//!
//! The read-write token lives only in [`BlobStore`]: it is sent as a
//! sensitive `Authorization` header to the Blob API and to the store's
//! private origin, and never appears in an error, a log line or a `Debug`
//! print. Neither URLs nor bodies from Vercel's responses are ever used as
//! destinations for the token.

use std::time::Duration;

use bytes::Bytes;
use reqwest::{header, redirect, Client, StatusCode, Url};

/// The environment variable holding the store's read-write token.
pub const TOKEN_ENV: &str = "BLOB_READ_WRITE_TOKEN";

const API_URL: &str = "https://vercel.com/api/blob/";
const TIMEOUT: Duration = Duration::from_secs(30);
/// Bound on what is read of a PUT receipt or an error body.
const SMALL_BODY_MAX: usize = 16 * 1024;
const INVALID_TOKEN: &str = "not a Vercel Blob read-write token (vercel_blob_rw_<store>_<secret>)";

/// Why a Blob request failed. Never carries the token or a response body.
#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    /// A PUT was refused because an object already exists at the pathname.
    #[error("an object already exists at this pathname")]
    AlreadyExists,
    /// Vercel answered with an error status (and, when it reads as one of
    /// Vercel's error codes, the code from its error JSON).
    #[error("Vercel Blob refused the {request} request (HTTP {status}{})", code_suffix(.code))]
    Rejected {
        request: &'static str,
        status: u16,
        code: Option<String>,
    },
    /// The request could not be made, or its answer was not usable.
    #[error("Vercel Blob {0}")]
    Failed(&'static str),
    /// A GET found an object larger than the caller accepts.
    #[error("the stored object is larger than {max} bytes")]
    TooLarge { max: u64 },
    /// The key is empty or has an empty, `.` or `..` segment.
    #[error("invalid Blob pathname")]
    InvalidKey,
}

fn code_suffix(code: &Option<String>) -> String {
    code.as_deref()
        .map(|code| format!(", code {code}"))
        .unwrap_or_default()
}

/// A client for one private Vercel Blob store.
#[derive(Clone)]
pub struct BlobStore {
    client: Client,
    auth: header::HeaderValue,
    store_id: String,
    api: Url,
    origin: Url,
}

impl std::fmt::Debug for BlobStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlobStore")
            .field("store_id", &self.store_id)
            .field("api", &self.api.as_str())
            .field("origin", &self.origin.as_str())
            .finish_non_exhaustive()
    }
}

/// The store id of a `vercel_blob_rw_<storeId>_<secret>` token.
fn store_id(token: &str) -> Result<&str, &'static str> {
    let (store, secret) = token
        .strip_prefix("vercel_blob_rw_")
        .and_then(|rest| rest.split_once('_'))
        .ok_or(INVALID_TOKEN)?;
    if store.is_empty()
        || store.len() > 63
        || !store.bytes().all(|c| c.is_ascii_alphanumeric())
        || secret.is_empty()
        || !secret.bytes().all(|c| c.is_ascii_graphic())
    {
        return Err(INVALID_TOKEN);
    }
    Ok(store)
}

impl BlobStore {
    /// A client for the store `token` belongs to, at Vercel's API and the
    /// store's private origin.
    ///
    /// # Errors
    /// `token` is not a Vercel Blob read-write token. Never the token.
    pub fn from_token(token: &str) -> Result<Self, &'static str> {
        let store = store_id(token)?;
        let origin = Url::parse(&format!("https://{store}.private.blob.vercel-storage.com/"))
            .map_err(|_| INVALID_TOKEN)?;
        let api = Url::parse(API_URL).map_err(|_| "invalid Blob API URL")?;
        Self::with_endpoints(token, api, origin)
    }

    /// Like [`BlobStore::from_token`], with the API and origin given, for
    /// tests against a local mock.
    ///
    /// # Errors
    /// `token` is not a Vercel Blob read-write token, or `origin` cannot
    /// have path segments.
    #[doc(hidden)]
    pub fn with_endpoints(token: &str, api: Url, origin: Url) -> Result<Self, &'static str> {
        let store = store_id(token)?;
        if origin.cannot_be_a_base() {
            return Err("invalid Blob origin");
        }
        let mut auth =
            header::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| INVALID_TOKEN)?;
        auth.set_sensitive(true);
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| "could not initialize the Blob client")?;
        Ok(Self {
            client,
            auth,
            store_id: store.to_owned(),
            api,
            origin,
        })
    }

    /// The store configured by `BLOB_READ_WRITE_TOKEN`: `None` when it is
    /// unset or blank, and (with a warning that never shows the value)
    /// when it is not a Vercel Blob read-write token.
    pub fn from_env() -> Option<Self> {
        match std::env::var(TOKEN_ENV) {
            Ok(value) => Self::from_value(&value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => {
                tracing::warn!("{TOKEN_ENV} is not valid UTF-8; attachment storage is disabled");
                None
            }
        }
    }

    fn from_value(value: &str) -> Option<Self> {
        let token = value.trim();
        if token.is_empty() {
            return None;
        }
        match Self::from_token(token) {
            Ok(store) => Some(store),
            Err(reason) => {
                tracing::warn!(
                    reason,
                    "{TOKEN_ENV} is unusable; attachment storage is disabled"
                );
                None
            }
        }
    }

    fn api_request(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        // @vercel/blob 2.9.0 requestApi: retain the token label's case (unlike
        // the DNS host), and identify this single PUT as attempt zero.
        let request_id = format!(
            "{}:{}:{}",
            self.store_id,
            chrono::Utc::now().timestamp_millis(),
            uuid::Uuid::new_v4().simple()
        );
        request
            .header(header::AUTHORIZATION, self.auth.clone())
            .header("x-vercel-blob-store-id", self.store_id.as_str())
            .header("x-api-blob-request-id", request_id)
            .header("x-api-blob-request-attempt", "0")
            .header("x-api-version", "13")
    }

    /// Stores `bytes` at `key`, privately, never overwriting.
    ///
    /// # Errors
    /// [`BlobError::AlreadyExists`] when `key` is taken, else why Vercel
    /// refused or could not be reached.
    pub async fn put(&self, key: &str, bytes: Bytes) -> Result<(), BlobError> {
        let url = self.object_url(key)?;
        let mut response = self
            .api_request(self.client.put(self.api.clone()))
            .query(&[("pathname", key)])
            .header("x-vercel-blob-access", "private")
            .header("x-allow-overwrite", "0")
            .header("x-add-random-suffix", "0")
            .header("x-content-type", "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|_| BlobError::Failed("PUT request failed"))?;
        if !response.status().is_success() {
            return Err(put_refusal(response).await);
        }
        // A 2xx alone does not confirm that the service stored the requested object.
        #[derive(serde::Deserialize)]
        struct Receipt {
            url: String,
            pathname: String,
        }
        let invalid = || BlobError::Failed("PUT answer was not the expected receipt");
        let body = read_small(&mut response).await.ok_or_else(invalid)?;
        let receipt: Receipt = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if receipt.url != url.as_str() || receipt.pathname != key {
            return Err(invalid());
        }
        Ok(())
    }

    /// The object at `key`, `None` when there is none.
    ///
    /// # Errors
    /// [`BlobError::TooLarge`] past `max_bytes`, else why Vercel refused
    /// or could not be reached.
    pub async fn get(&self, key: &str, max_bytes: u64) -> Result<Option<Vec<u8>>, BlobError> {
        let mut response = self
            .client
            .get(self.object_url(key)?)
            .header(header::AUTHORIZATION, self.auth.clone())
            .send()
            .await
            .map_err(|_| BlobError::Failed("GET request failed"))?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::OK => (),
            _ => return Err(rejected("GET", response).await.0),
        }
        let too_large = || BlobError::TooLarge { max: max_bytes };
        if response.content_length().is_some_and(|len| len > max_bytes) {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| BlobError::Failed("GET body failed"))?
        {
            if bytes.len() as u64 + chunk.len() as u64 > max_bytes {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some(bytes))
    }

    /// `origin/<key>`, each segment of `key` percent-encoded.
    fn object_url(&self, key: &str) -> Result<Url, BlobError> {
        if key
            .split('/')
            .any(|segment| matches!(segment, "" | "." | ".."))
        {
            return Err(BlobError::InvalidKey);
        }
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .map_err(|_| BlobError::Failed("origin cannot hold a path"))?
            .pop_if_empty()
            .extend(key.split('/'));
        Ok(url)
    }
}

/// At most [`SMALL_BODY_MAX`] bytes of `response`'s body; `None` past it
/// or when the body fails.
async fn read_small(response: &mut reqwest::Response) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > SMALL_BODY_MAX - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// A refused PUT: [`BlobError::AlreadyExists`] for HTTP 409, an error
/// code containing `exist`, or an error message saying the blob already
/// exists (the message is only inspected, never shown); else
/// [`BlobError::Rejected`].
async fn put_refusal(response: reqwest::Response) -> BlobError {
    let (error, message) = rejected("PUT", response).await;
    let exists = match &error {
        BlobError::Rejected { status, code, .. } => {
            *status == StatusCode::CONFLICT.as_u16()
                || code
                    .as_deref()
                    .is_some_and(|code| code.to_ascii_lowercase().contains("exist"))
                || message.is_some_and(|m| m.to_ascii_lowercase().contains("already exist"))
        }
        _ => false,
    };
    if exists {
        BlobError::AlreadyExists
    } else {
        error
    }
}

/// Why Vercel turned a request away: its HTTP status and, when the body
/// is Vercel's error JSON, its error code. Never the body itself; the
/// error message is handed back separately for classification only.
async fn rejected(
    request: &'static str,
    mut response: reqwest::Response,
) -> (BlobError, Option<String>) {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: Option<String>,
        message: Option<String>,
    }
    let status = response.status().as_u16();
    let detail = read_small(&mut response)
        .await
        .and_then(|body| serde_json::from_slice::<Body>(&body).ok())
        .map(|body| body.error);
    let (code, message) = detail.map_or((None, None), |d| (d.code, d.message));
    let code = code.filter(|code| is_error_code(code));
    let error = BlobError::Rejected {
        request,
        status,
        code,
    };
    (error, message)
}

/// Whether `code` reads as one of Vercel's error codes, so it can be
/// shown: a short word of letters, digits, `_` and `-`.
fn is_error_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[cfg(test)]
mod tests;
