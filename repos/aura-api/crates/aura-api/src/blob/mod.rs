//! [`BlobStore`]: the private Vercel Blob store uploads are kept in.
//!
//! It speaks the private protocol of `@vercel/blob` (2.9.0, API version
//! 13), as the harness did when it wrote to Blob directly (it was checked
//! against the live service): a `PUT` to the Blob API with the pathname in
//! the query, and a `GET` of the object from the store's private host,
//! both with the read-write token as a bearer.
//!
//! # Invariants
//!
//! - The token only ever goes to the configured API and store origins:
//!   redirects are not followed, and no URL from a response is called.
//! - The token is never logged or put in an error: its header value is
//!   marked sensitive, and a [`BlobError`] carries only the HTTP status and
//!   Vercel's error code, never a response body.
//! - Uploads are never overwritten (`x-allow-overwrite: 0`); note
//!   objects, named by their hash, may be ([`Overwrite`]). Every object
//!   keeps the exact pathname asked for (`x-add-random-suffix: 0`).
//! - A `PUT` counts as stored only when Vercel's receipt names the same
//!   pathname and object URL; every response body is read with a bound.

mod read;
#[cfg(test)]
mod tests;

use crate::config::BlobConfig;
use read::{read_bounded, rejected};
use reqwest::{header, redirect, Client, StatusCode, Url};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Blob API every `PUT` goes to.
const API_URL: &str = "https://vercel.com/api/blob/";
/// Longest connecting to Blob may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest `PUT` receipt read.
const RECEIPT_LIMIT: usize = 16 * 1024;

/// A Blob request that failed. It names the request, the status and
/// Vercel's error code at most: never the token or a body.
#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    /// The client couldn't be set up.
    #[error("the Blob client could not be set up: {0}")]
    Setup(&'static str),
    /// Blob didn't answer within the timeout.
    #[error("the Blob {request} timed out")]
    Timeout {
        /// `PUT`, `GET` or `DELETE`.
        request: &'static str,
    },
    /// The request couldn't be sent or its answer read.
    #[error("the Blob {request} failed")]
    Request {
        /// `PUT`, `GET` or `DELETE`.
        request: &'static str,
    },
    /// Blob answered with an error status.
    #[error("Blob refused the {request} (HTTP {status}, code {})", code.as_deref().unwrap_or("none"))]
    Rejected {
        /// `PUT`, `GET` or `DELETE`.
        request: &'static str,
        /// The HTTP status.
        status: u16,
        /// Vercel's error code, when the body was its error JSON.
        code: Option<String>,
    },
    /// Blob answered 2xx with something that isn't the expected answer.
    #[error("Blob answered the {request} wrongly: {why}")]
    Invalid {
        /// `PUT`, `GET` or `DELETE`.
        request: &'static str,
        /// What was wrong with it.
        why: &'static str,
    },
}

/// What a `PUT` answers when it stored the object.
#[derive(serde::Deserialize)]
struct Receipt {
    url: String,
    pathname: String,
}

/// Whether a `PUT` may replace an object already at its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overwrite {
    /// Never: Blob refuses the `PUT` (uploads).
    Never,
    /// Yes: the key names its bytes (note objects, by hash).
    Allowed,
}

/// The private Blob store: where objects are written and read.
#[derive(Debug)]
pub struct BlobStore {
    client: Client,
    auth: header::HeaderValue,
    store_id: String,
    api: Url,
    origin: Url,
}

impl BlobStore {
    /// The store `config`'s token is for, at Vercel.
    ///
    /// # Errors
    /// [`BlobError::Setup`] when the HTTP client can't be built.
    pub fn new(config: &BlobConfig) -> Result<Self, BlobError> {
        let origin = format!(
            "https://{}.private.blob.vercel-storage.com/",
            config.store_id
        );
        Self::with_urls(config, API_URL, &origin)
    }

    /// The store `config`'s token is for, with the Blob API at `api` and
    /// objects under `origin`: for tests, which point both at a fake.
    ///
    /// # Errors
    /// [`BlobError::Setup`] for a URL that can't be used, a token that
    /// can't be a header, or an HTTP client that can't be built.
    #[doc(hidden)]
    pub fn with_urls(config: &BlobConfig, api: &str, origin: &str) -> Result<Self, BlobError> {
        let bearer = format!("Bearer {}", config.read_write_token.expose());
        let mut auth = header::HeaderValue::from_str(&bearer)
            .map_err(|_| BlobError::Setup("the token can't be sent as a header"))?;
        auth.set_sensitive(true);
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(config.timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(concat!("aura-api/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| BlobError::Setup("no HTTP client"))?;
        let url =
            |raw: &str| Url::parse(raw).map_err(|_| BlobError::Setup("a Blob URL is invalid"));
        let origin = url(origin)?;
        if origin.cannot_be_a_base() {
            return Err(BlobError::Setup("the Blob origin can't hold a path"));
        }
        Ok(Self {
            client,
            auth,
            store_id: config.store_id.clone(),
            api: url(api)?,
            origin,
        })
    }

    /// Store `bytes` at `key` (`/`-separated pathname). With
    /// [`Overwrite::Never`] an object already there is never replaced
    /// (Blob refuses the `PUT`); with [`Overwrite::Allowed`] it is, for
    /// content-addressed objects, where the same key always holds the
    /// same bytes and a retried `PUT` must succeed.
    ///
    /// # Errors
    /// [`BlobError::Timeout`] past the timeout, [`BlobError::Rejected`]
    /// when Blob refuses (an object already at `key` included, unless
    /// overwriting), [`BlobError::Invalid`] for a receipt that doesn't
    /// confirm `key`, [`BlobError::Request`] when the request fails
    /// otherwise.
    pub async fn put(
        &self,
        key: &str,
        bytes: Vec<u8>,
        overwrite: Overwrite,
    ) -> Result<(), BlobError> {
        const PUT: &str = "PUT";
        let allow = match overwrite {
            Overwrite::Never => "0",
            Overwrite::Allowed => "1",
        };
        let response = self
            .api_request(self.client.put(self.api.clone()))
            .query(&[("pathname", key)])
            .header("x-vercel-blob-access", "private")
            .header("x-allow-overwrite", allow)
            .header("x-add-random-suffix", "0")
            .header("x-content-type", "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|e| failed(PUT, &e))?;
        if !response.status().is_success() {
            return Err(rejected(PUT, response).await);
        }
        // A 2xx alone doesn't confirm Blob stored the object asked for.
        let invalid = |why| BlobError::Invalid { request: PUT, why };
        let body = read_bounded(PUT, response, RECEIPT_LIMIT)
            .await?
            .ok_or_else(|| invalid("the receipt is too large"))?;
        let receipt: Receipt =
            serde_json::from_slice(&body).map_err(|_| invalid("the receipt isn't one"))?;
        if receipt.pathname != key || receipt.url != self.object_url(key).as_str() {
            return Err(invalid("the receipt names another object"));
        }
        Ok(())
    }

    /// The object at `key`, `None` when there is none; at most `limit`
    /// bytes.
    ///
    /// # Errors
    /// [`BlobError::Invalid`] for an object over `limit`, and as
    /// [`Self::put`] otherwise.
    pub async fn get(&self, key: &str, limit: usize) -> Result<Option<Vec<u8>>, BlobError> {
        const GET: &str = "GET";
        let response = self
            .client
            .get(self.object_url(key))
            .header(header::AUTHORIZATION, self.auth.clone())
            .send()
            .await
            .map_err(|e| failed(GET, &e))?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::OK => {}
            _ => return Err(rejected(GET, response).await),
        }
        let bytes = read_bounded(GET, response, limit)
            .await?
            .ok_or(BlobError::Invalid {
                request: GET,
                why: "the object is larger than any upload",
            })?;
        Ok(Some(bytes))
    }

    /// Delete the objects at `keys`, as `@vercel/blob`'s `del` does: a
    /// `POST` of their URLs to the Blob API's `delete`. Deleting an
    /// object that isn't there is not an error.
    ///
    /// # Errors
    /// As [`Self::put`].
    pub async fn delete(&self, keys: &[String]) -> Result<(), BlobError> {
        const DELETE: &str = "DELETE";
        if keys.is_empty() {
            return Ok(());
        }
        let urls: Vec<String> = keys
            .iter()
            .map(|key| self.object_url(key).to_string())
            .collect();
        let api = self.api.join("delete").map_err(|_| BlobError::Invalid {
            request: DELETE,
            why: "the Blob API URL can't take a path",
        })?;
        let response = self
            .api_request(self.client.post(api))
            .json(&serde_json::json!({ "urls": urls }))
            .send()
            .await
            .map_err(|e| failed(DELETE, &e))?;
        if !response.status().is_success() {
            return Err(rejected(DELETE, response).await);
        }
        Ok(())
    }

    /// The object's URL: the store's origin, then `key`'s segments each
    /// percent-encoded.
    fn object_url(&self, key: &str) -> Url {
        let mut url = self.origin.clone();
        // `with_urls` checked the origin can be a base, so this is `Ok`.
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().extend(key.split('/'));
        }
        url
    }

    /// `request` with the headers every Blob API call carries.
    fn api_request(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        // As @vercel/blob 2.9.0's requestApi: the store id keeps its case
        // (unlike the DNS host), and this single PUT is attempt zero.
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let request_id = format!(
            "{}:{millis}:{}",
            self.store_id,
            aura_db::Uuid::now_v7().simple()
        );
        request
            .header(header::AUTHORIZATION, self.auth.clone())
            .header("x-vercel-blob-store-id", self.store_id.as_str())
            .header("x-api-blob-request-id", request_id)
            .header("x-api-blob-request-attempt", "0")
            .header("x-api-version", "13")
    }
}

/// A transport failure: a timeout, or anything else. The reqwest error
/// itself is dropped; it adds nothing a caller can act on.
fn failed(request: &'static str, error: &reqwest::Error) -> BlobError {
    if error.is_timeout() {
        BlobError::Timeout { request }
    } else {
        BlobError::Request { request }
    }
}
