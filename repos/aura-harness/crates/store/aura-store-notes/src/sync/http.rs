//! [`HttpCloud`]: the [`SyncCloud`] that talks to textcat's cloud
//! service over HTTP.
//!
//! Every `/api/v1` call carries the zOS bearer and `x-textcat-device`;
//! Blob URLs are presigned and get neither. Calls time out after
//! [`CONNECT_TIMEOUT`] to connect and [`REQUEST_TIMEOUT`] in all, and
//! transfers run [`PARALLEL_TRANSFERS`] at once. Nothing is retried here:
//! the pass reruns instead ([`super::schedule`]).
//!
//! The engine is blocking, so the client runs its requests on a
//! current-thread runtime of its own. It must be called from a plain
//! thread, never from inside an async runtime.
//!
//! The token is never logged, and error texts drop request URLs, which
//! for Blob transfers carry signatures.

use super::api::{Route, CHANGES_PAGE_LIMIT, CONNECT_TIMEOUT, PARALLEL_TRANSFERS, REQUEST_TIMEOUT};
use super::wire::{
    ChangesPage, CommitEntry, CommitResult, DownloadTarget, Library, ObjectRef, UploadTarget,
};
use super::{CloudError, SyncCloud};
use futures_util::stream::{self, StreamExt};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// textcat's cloud, unless `TEXTCAT_CLOUD_API_URL` says otherwise.
pub const DEFAULT_BASE_URL: &str = "https://textcat-cloud.vercel.app";
/// The variable that points sync at another cloud, as in textcat.
pub const BASE_URL_VAR: &str = "TEXTCAT_CLOUD_API_URL";

/// The cloud's base URL from `lookup` (the environment), trailing
/// slashes trimmed; [`DEFAULT_BASE_URL`] when unset or blank.
#[must_use]
pub fn base_url_from(lookup: impl Fn(&str) -> Option<String>) -> String {
    lookup(BASE_URL_VAR)
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned())
}

/// What a client is made from.
pub struct HttpConfig {
    /// The cloud's base URL, without a trailing slash
    pub base_url: String,
    /// The zOS access token
    pub token: String,
    /// This device's id ([`super::naming::is_device_id`])
    pub device_id: String,
}

/// The HTTP client for textcat's cloud.
pub struct HttpCloud {
    http: reqwest::Client,
    runtime: tokio::runtime::Runtime,
    base_url: String,
    token: String,
    device_id: String,
    page_limit: usize,
}

impl std::fmt::Debug for HttpCloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpCloud")
            .field("base_url", &self.base_url)
            .field("device_id", &self.device_id)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Libraries {
    libraries: Vec<Library>,
}
#[derive(Deserialize)]
struct Created {
    library: Library,
}
#[derive(Deserialize)]
struct Uploads {
    uploads: Vec<UploadTarget>,
}
#[derive(Deserialize)]
struct Downloads {
    downloads: Vec<DownloadTarget>,
}
#[derive(Deserialize)]
struct Results {
    results: Vec<CommitResult>,
}
#[derive(Serialize)]
struct Device<'a> {
    name: &'a str,
}
#[derive(Serialize)]
struct Commit<'a> {
    entries: &'a [CommitEntry],
    #[serde(skip_serializing_if = "Option::is_none")]
    device: Option<Device<'a>>,
}

impl HttpCloud {
    /// A client for `config`.
    ///
    /// # Errors
    /// [`CloudError::Offline`] when the HTTP client or its runtime can't
    /// be built.
    pub fn new(config: HttpConfig) -> Result<Self, CloudError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| CloudError::unreachable(e.without_url()))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(CloudError::unreachable)?;
        Ok(Self {
            http,
            runtime,
            base_url: config.base_url.trim_end_matches('/').to_owned(),
            token: config.token,
            device_id: config.device_id,
            page_limit: CHANGES_PAGE_LIMIT,
        })
    }

    /// Ask for pages of at most `limit` entries (the cloud caps it at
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

    fn api(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}/api/v1/{path}", self.base_url))
            .bearer_auth(&self.token)
            .header("x-textcat-device", &self.device_id)
    }

    /// Send `request` to the route `route`; its body as `T`.
    fn call<T: DeserializeOwned>(
        &self,
        route: Route<'_>,
        request: reqwest::RequestBuilder,
    ) -> Result<T, CloudError> {
        self.block_on(async {
            let response = request
                .send()
                .await
                .map_err(|e| CloudError::unreachable(e.without_url()))?;
            let status = response.status().as_u16();
            let body = response
                .bytes()
                .await
                .map_err(|e| CloudError::unreachable(e.without_url()))?;
            if !(200..300).contains(&status) {
                return Err(CloudError::from_response(route, status, &body));
            }
            serde_json::from_slice(&body).map_err(|e| CloudError::Refused {
                status,
                code: super::api::ErrorCode::Other("unreadable".into()),
                message: format!("the cloud's answer couldn't be read: {e}"),
            })
        })?
    }
}

/// Whether `id` is safe in a URL path: library ids are lowercase UUIDs.
fn checked_library(id: &str) -> Result<&str, CloudError> {
    let fine = !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-');
    if fine {
        Ok(id)
    } else {
        Err(CloudError::LibraryGone(id.to_owned()))
    }
}

impl SyncCloud for HttpCloud {
    fn libraries(&self) -> Result<Vec<Library>, CloudError> {
        let request = self.api(reqwest::Method::GET, "libraries");
        Ok(self.call::<Libraries>(Route::Account, request)?.libraries)
    }

    fn create_library(&self, name: &str) -> Result<Library, CloudError> {
        let request = self
            .api(reqwest::Method::POST, "libraries")
            .json(&serde_json::json!({ "name": name }));
        Ok(self.call::<Created>(Route::Account, request)?.library)
    }

    fn delete_library(&self, library: &str) -> Result<(), CloudError> {
        let id = checked_library(library)?;
        let request = self.api(reqwest::Method::DELETE, &format!("libraries/{id}"));
        self.call::<serde_json::Value>(Route::Library(id), request)
            .map(drop)
    }

    fn changes(&self, library: &str, since: u64) -> Result<ChangesPage, CloudError> {
        let id = checked_library(library)?;
        let path = format!(
            "libraries/{id}/changes?since={since}&limit={}",
            self.page_limit
        );
        let request = self.api(reqwest::Method::GET, &path);
        self.call(Route::Library(id), request)
    }

    fn upload_urls(&self, objects: &[ObjectRef]) -> Result<Vec<UploadTarget>, CloudError> {
        let request = self
            .api(reqwest::Method::POST, "objects/upload-urls")
            .json(&serde_json::json!({ "objects": objects }));
        Ok(self.call::<Uploads>(Route::Account, request)?.uploads)
    }

    fn download_urls(&self, hashes: &[String]) -> Result<Vec<DownloadTarget>, CloudError> {
        let request = self
            .api(reqwest::Method::POST, "objects/download-urls")
            .json(&serde_json::json!({ "hashes": hashes }));
        Ok(self
            .call::<Downloads>(Route::DownloadUrls, request)?
            .downloads)
    }

    fn put_blobs(&self, uploads: &[(UploadTarget, Vec<u8>)]) -> Vec<Result<(), CloudError>> {
        let all = stream::iter(
            uploads
                .iter()
                .map(|(target, bytes)| put(&self.http, target, bytes)),
        )
        .buffered(PARALLEL_TRANSFERS)
        .collect::<Vec<_>>();
        self.block_on(all)
            .unwrap_or_else(|error| uploads.iter().map(|_| Err(error.clone())).collect())
    }

    fn get_blobs(&self, downloads: &[DownloadTarget]) -> Vec<Result<Vec<u8>, CloudError>> {
        let all = stream::iter(downloads.iter().map(|target| get(&self.http, target)))
            .buffered(PARALLEL_TRANSFERS)
            .collect::<Vec<_>>();
        self.block_on(all)
            .unwrap_or_else(|error| downloads.iter().map(|_| Err(error.clone())).collect())
    }

    fn commit(
        &self,
        library: &str,
        entries: &[CommitEntry],
        device: Option<&str>,
    ) -> Result<Vec<CommitResult>, CloudError> {
        let id = checked_library(library)?;
        let body = Commit {
            entries,
            device: device.map(|name| Device { name }),
        };
        let request = self
            .api(reqwest::Method::POST, &format!("libraries/{id}/commit"))
            .json(&body);
        Ok(self.call::<Results>(Route::Library(id), request)?.results)
    }
}

/// PUT `bytes` to a presigned target with exactly its headers.
async fn put(
    http: &reqwest::Client,
    target: &UploadTarget,
    bytes: &[u8],
) -> Result<(), CloudError> {
    let method = reqwest::Method::from_bytes(target.method.as_bytes())
        .map_err(|_| CloudError::Transfer(format!("upload method {}", target.method)))?;
    let mut request = http.request(method, &target.url).body(bytes.to_vec());
    for (name, value) in &target.headers {
        request = request.header(name, value);
    }
    let response = request
        .send()
        .await
        .map_err(|e| CloudError::Transfer(e.without_url().to_string()))?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(CloudError::Transfer(format!(
            "uploading {} got {status}",
            target.sha256
        )))
    }
}

/// GET a presigned target's bytes.
async fn get(http: &reqwest::Client, target: &DownloadTarget) -> Result<Vec<u8>, CloudError> {
    let failed = |e: reqwest::Error| CloudError::Transfer(e.without_url().to_string());
    let response = http.get(&target.url).send().await.map_err(failed)?;
    let status = response.status();
    if !status.is_success() {
        return Err(CloudError::Transfer(format!(
            "downloading {} got {status}",
            target.sha256
        )));
    }
    Ok(response.bytes().await.map_err(failed)?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_url_comes_from_textcats_variable_trimmed() {
        let set = |value: &'static str| move |_: &str| Some(value.to_owned());
        assert_eq!(base_url_from(|_| None), DEFAULT_BASE_URL);
        assert_eq!(base_url_from(set("http://h:1//")), "http://h:1");
        assert_eq!(base_url_from(set("  ")), DEFAULT_BASE_URL);
    }

    #[test]
    fn a_library_id_that_isnt_a_uuid_never_reaches_a_url() {
        assert!(checked_library("0f3c-9a").is_ok());
        assert!(checked_library("../me").is_err());
        assert!(checked_library("").is_err());
    }
}
