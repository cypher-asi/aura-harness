//! [`ApiCloud`]: the [`SyncCloud`] that talks to aura-api's notes routes
//! over HTTP.
//!
//! Every call carries the signed-in user's zID access token as a bearer,
//! set before each pass ([`ApiCloud::set_token`]): tokens last minutes,
//! so the caller hands a fresh one. Calls time out after
//! [`CONNECT_TIMEOUT`] to connect and [`REQUEST_TIMEOUT`] in all, and
//! object transfers run [`PARALLEL_TRANSFERS`] at once. Nothing is
//! retried here: the pass reruns instead ([`super::schedule`]).
//!
//! The engine is blocking, so the client runs its requests on a
//! current-thread runtime of its own. It must be called from a plain
//! thread, never from inside an async runtime.
//!
//! The token is never logged, and error texts drop request URLs.

use super::api::{
    ErrorCode, Route, CHANGES_PAGE_LIMIT, CONNECT_TIMEOUT, PARALLEL_TRANSFERS, REQUEST_TIMEOUT,
};
use super::wire::{ChangesPage, CommitEntry, CommitResult, Library};
use super::{CloudError, SyncCloud};
use futures_util::stream::{self, StreamExt};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The HTTP client for aura-api's notes routes.
pub struct ApiCloud {
    http: reqwest::Client,
    runtime: tokio::runtime::Runtime,
    origin: String,
    token: String,
    page_limit: usize,
}

impl std::fmt::Debug for ApiCloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiCloud")
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Libraries {
    libraries: Vec<Library>,
}
#[derive(Deserialize)]
struct OneLibrary {
    library: Library,
}
#[derive(Deserialize)]
struct Missing {
    missing: Vec<String>,
}
#[derive(Deserialize)]
struct Results {
    results: Vec<CommitResult>,
}
#[derive(Serialize)]
struct Commit<'a> {
    entries: &'a [CommitEntry],
}

impl ApiCloud {
    /// A client for aura-api at `origin` (`https://host[:port]`), calling
    /// as `token`.
    ///
    /// # Errors
    /// [`CloudError::Offline`] when the HTTP client or its runtime can't
    /// be built.
    pub fn new(origin: &str, token: String) -> Result<Self, CloudError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| CloudError::unreachable(e.without_url()))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(CloudError::unreachable)?;
        Ok(Self {
            http,
            runtime,
            origin: origin.trim().trim_end_matches('/').to_owned(),
            token,
            page_limit: CHANGES_PAGE_LIMIT,
        })
    }

    /// Call as `token` from now on: a renewed one.
    pub fn set_token(&mut self, token: String) {
        self.token = token;
    }

    /// Ask for pages of at most `limit` entries (aura-api caps it at
    /// [`CHANGES_PAGE_LIMIT`]).
    #[must_use]
    pub const fn with_page_limit(mut self, limit: usize) -> Self {
        self.page_limit = limit;
        self
    }

    fn block_on<T>(&self, call: impl std::future::Future<Output = T>) -> Result<T, CloudError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(CloudError::Transfer(
                "the sync client was called from inside an async runtime".into(),
            ));
        }
        Ok(self.runtime.block_on(call))
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}/v1/notes/{path}", self.origin))
            .bearer_auth(&self.token)
    }

    /// Send `request` to the route `route`; its body as `T`.
    fn call<T: DeserializeOwned>(
        &self,
        route: Route<'_>,
        request: reqwest::RequestBuilder,
    ) -> Result<T, CloudError> {
        self.block_on(async {
            let (status, body) = send(route, request).await?;
            serde_json::from_slice(&body).map_err(|e| CloudError::Refused {
                status,
                code: ErrorCode::Other("unreadable".into()),
                message: format!("aura-api's answer couldn't be read: {e}"),
            })
        })?
    }
}

/// Send `request`; its status and body when 2xx.
async fn send(
    route: Route<'_>,
    request: reqwest::RequestBuilder,
) -> Result<(u16, Vec<u8>), CloudError> {
    let response = request
        .send()
        .await
        .map_err(|e| CloudError::unreachable(e.without_url()))?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|e| CloudError::unreachable(e.without_url()))?;
    if (200..300).contains(&status) {
        Ok((status, body.to_vec()))
    } else {
        Err(CloudError::from_response(route, status, &body))
    }
}

/// `id` if it is safe in a URL path: library ids are UUIDs.
fn checked_library(id: &str) -> Result<&str, CloudError> {
    let fine = !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if fine {
        Ok(id)
    } else {
        Err(CloudError::LibraryGone(id.to_owned()))
    }
}

/// `hash` if it is a SHA-256 in lowercase hex, safe in a URL path.
fn checked_hash(hash: &str) -> Result<&str, CloudError> {
    let fine = hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if fine {
        Ok(hash)
    } else {
        Err(CloudError::MissingObject(hash.to_owned()))
    }
}

impl SyncCloud for ApiCloud {
    fn libraries(&self) -> Result<Vec<Library>, CloudError> {
        let request = self.request(reqwest::Method::GET, "libraries");
        Ok(self.call::<Libraries>(Route::Account, request)?.libraries)
    }

    fn create_library(&self, name: &str) -> Result<Library, CloudError> {
        let request = self
            .request(reqwest::Method::POST, "libraries")
            .json(&serde_json::json!({ "name": name }));
        Ok(self.call::<OneLibrary>(Route::Account, request)?.library)
    }

    fn changes(&self, library: &str, since: u64) -> Result<ChangesPage, CloudError> {
        let id = checked_library(library)?;
        let path = format!(
            "libraries/{id}/changes?since={since}&limit={}",
            self.page_limit
        );
        let request = self.request(reqwest::Method::GET, &path);
        self.call(Route::Library(id), request)
    }

    fn missing_objects(&self, hashes: &[String]) -> Result<Vec<String>, CloudError> {
        let request = self
            .request(reqwest::Method::POST, "objects/missing")
            .json(&serde_json::json!({ "hashes": hashes }));
        Ok(self.call::<Missing>(Route::Account, request)?.missing)
    }

    fn put_objects(&self, objects: &[(String, Vec<u8>)]) -> Vec<Result<(), CloudError>> {
        let all = stream::iter(objects.iter().map(|(hash, bytes)| self.put(hash, bytes)))
            .buffered(PARALLEL_TRANSFERS)
            .collect::<Vec<_>>();
        self.block_on(all)
            .unwrap_or_else(|error| objects.iter().map(|_| Err(error.clone())).collect())
    }

    fn get_objects(&self, hashes: &[String]) -> Vec<Result<Vec<u8>, CloudError>> {
        let all = stream::iter(hashes.iter().map(|hash| self.get(hash)))
            .buffered(PARALLEL_TRANSFERS)
            .collect::<Vec<_>>();
        self.block_on(all)
            .unwrap_or_else(|error| hashes.iter().map(|_| Err(error.clone())).collect())
    }

    fn commit(
        &self,
        library: &str,
        entries: &[CommitEntry],
    ) -> Result<Vec<CommitResult>, CloudError> {
        let id = checked_library(library)?;
        let request = self
            .request(reqwest::Method::POST, &format!("libraries/{id}/commit"))
            .json(&Commit { entries });
        Ok(self.call::<Results>(Route::Library(id), request)?.results)
    }
}

impl ApiCloud {
    /// Keep `bytes` as the contents `hash`.
    async fn put(&self, hash: &str, bytes: &[u8]) -> Result<(), CloudError> {
        let hash = checked_hash(hash)?;
        let request = self
            .request(reqwest::Method::PUT, &format!("objects/{hash}"))
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(bytes.to_vec());
        send(Route::Account, request).await.map(drop)
    }

    /// The bytes of the contents `hash`.
    async fn get(&self, hash: &str) -> Result<Vec<u8>, CloudError> {
        let hash = checked_hash(hash)?;
        let request = self.request(reqwest::Method::GET, &format!("objects/{hash}"));
        send(Route::Object, request).await.map(|(_, body)| body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_hashes_that_arent_safe_never_reach_a_url() {
        assert!(checked_library("0190f0f0-0000-7000-8000-00000000000a").is_ok());
        assert!(checked_library("../me").is_err());
        assert!(checked_library("").is_err());
        assert!(checked_hash(&"a".repeat(64)).is_ok());
        assert!(checked_hash(&"A".repeat(64)).is_err());
        assert!(checked_hash("../x").is_err());
    }

    #[test]
    fn the_origin_is_trimmed_and_the_token_never_shows() {
        let cloud = ApiCloud::new(" https://api.aura.ai/ ", "secret-token".into()).unwrap();
        let shown = format!("{cloud:?}");
        assert!(shown.contains("https://api.aura.ai\""), "{shown}");
        assert!(!shown.contains("secret-token"), "{shown}");
    }
}
