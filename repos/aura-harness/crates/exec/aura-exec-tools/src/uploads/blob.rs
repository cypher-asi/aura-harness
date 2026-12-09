//! Server-side Vercel Blob transport. Neither URLs in records nor URLs in
//! service responses are ever used as credential destinations.
use super::provision::{read_token, TOKEN_FILE};
use super::{check_limits, AttachmentRef, AttachmentSize, UploadError, IO_TIMEOUT};
use reqwest::{header, redirect, Client, StatusCode, Url};

#[derive(Clone, Debug)]
pub(super) struct Blob {
    client: Client,
    auth: header::HeaderValue,
    store_id: String,
    api: Url,
    origin: Url,
}

impl Blob {
    /// The Blob store uploads under `root` go to: the hub's provisioned
    /// `<data dir>/private-blob.token` when there is one, else
    /// `env_token` (`BLOB_READ_WRITE_TOKEN` from the app's env files),
    /// else none, and uploads stay on this computer.
    ///
    /// # Errors
    /// A token file that is there but unsafe or unreadable, or a token
    /// that is not a Vercel Blob read-write token. Never the token.
    pub(super) fn resolve(
        root: &std::path::Path,
        env_token: Option<&str>,
    ) -> Result<Option<Self>, &'static str> {
        let from_env = || {
            env_token
                .map(|token| Self::configure(token.trim()))
                .transpose()
        };
        let Some(path) = root.parent().map(|data| data.join(TOKEN_FILE)) else {
            return from_env();
        };
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => from_env().and_then(|b| b.map(Some).ok_or("cannot read <data dir>/private-blob.token")),
            _ => Self::from_file(&path).map(Some),
        }
    }

    fn from_file(path: &std::path::Path) -> Result<Self, &'static str> {
        use std::fs;

        let unreadable = "cannot read <data dir>/private-blob.token; ask the hub operator to provision private attachment storage";
        let entry = fs::symlink_metadata(path).map_err(|_| unreadable)?;
        let not_regular = "private-blob.token must be a regular file, not a symlink";
        if !entry.is_file() {
            return Err(not_regular);
        }
        let file = fs::File::open(path).map_err(|_| unreadable)?;
        let opened = file.metadata().map_err(|_| unreadable)?;
        if !opened.is_file() {
            return Err(not_regular);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (opened.dev(), opened.ino()) != (entry.dev(), entry.ino()) {
                return Err("private-blob.token changed while opening");
            }
            if !matches!(opened.mode() & 0o7777, 0o400 | 0o600) {
                return Err("private-blob.token must have mode 0400 or 0600");
            }
        }
        let token = read_token(file)?;
        Self::configure(token.trim_end_matches(['\r', '\n']))
    }

    pub(super) fn store_label(token: &str) -> Result<&str, &'static str> {
        let invalid = "invalid token in private-blob.token";
        let (store, secret) = token
            .strip_prefix("vercel_blob_rw_")
            .and_then(|rest| rest.split_once('_'))
            .ok_or(invalid)?;
        if store.is_empty()
            || store.len() > 63
            || !store.bytes().all(|c| c.is_ascii_alphanumeric())
            || secret.is_empty()
            || !secret.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(invalid);
        }
        Ok(store)
    }

    fn configure(token: &str) -> Result<Self, &'static str> {
        let store = Self::store_label(token)?;
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| "invalid token in private-blob.token")?;
        auth.set_sensitive(true);
        Ok(Self {
            auth,
            store_id: store.to_owned(),
            origin: Url::parse(&format!("https://{store}.private.blob.vercel-storage.com/"))
                .map_err(|_| "invalid token in private-blob.token")?,
            api: Url::parse("https://vercel.com/api/blob/").map_err(|_| "invalid Blob API URL")?,
            client: Client::builder()
                .redirect(redirect::Policy::none())
                .timeout(IO_TIMEOUT)
                .build()
                .map_err(|_| "could not initialize Blob client")?,
        })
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

    pub(super) async fn put(&self, r: &AttachmentRef, bytes: &[u8]) -> Result<(), UploadError> {
        validate(r)?;
        if bytes.len() as u64 != r.bytes {
            return Err(UploadError::Blob("original size mismatch"));
        }
        let key = format!("uploads/{}/{}", r.upload_id, r.name);
        let mut response = self
            .api_request(self.client.put(self.api.clone()))
            .query(&[("pathname", &key)])
            .header("x-vercel-blob-access", "private")
            .header("x-allow-overwrite", "0")
            .header("x-add-random-suffix", "0")
            .header("x-content-type", "application/octet-stream")
            .body(bytes.to_vec())
            .send()
            .await
            .map_err(|_| UploadError::Blob("PUT request failed"))?;
        if !response.status().is_success() {
            return Err(rejected("PUT", response).await);
        }
        // A 2xx alone does not confirm that the service stored the requested object.
        #[derive(serde::Deserialize)]
        struct Receipt {
            url: String,
            pathname: String,
        }
        let invalid = || UploadError::Blob("invalid PUT response");
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| invalid())? {
            if chunk.len() > 16 * 1024 - body.len() {
                return Err(invalid());
            }
            body.extend_from_slice(&chunk);
        }
        let receipt: Receipt = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if receipt.url != self.object_url(r)?.as_str() || receipt.pathname != key {
            return Err(invalid());
        }
        Ok(())
    }

    fn object_url(&self, r: &AttachmentRef) -> Result<Url, UploadError> {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .map_err(|_| UploadError::Blob("invalid Blob origin"))?
            .pop_if_empty()
            .extend(["uploads", r.upload_id.as_str(), &r.name]);
        Ok(url)
    }

    pub(super) async fn get(&self, r: &AttachmentRef) -> Result<Option<Vec<u8>>, UploadError> {
        validate(r)?;
        let mut response = self
            .client
            .get(self.object_url(r)?)
            .header(header::AUTHORIZATION, self.auth.clone())
            .send()
            .await
            .map_err(|_| UploadError::Blob("GET request failed"))?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::OK => (),
            _ => return Err(rejected("GET", response).await),
        }
        let mismatch = || UploadError::Blob("original size mismatch");
        if response.content_length().is_some_and(|len| len != r.bytes) {
            return Err(mismatch());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| UploadError::Blob("GET body failed"))?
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
}

/// Why Vercel turned a request away: its HTTP status and, when the body
/// is Vercel's error JSON, its error code. Never the body itself.
async fn rejected(request: &'static str, response: reqwest::Response) -> UploadError {
    #[derive(serde::Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: String,
    }
    let status = response.status().as_u16();
    let mut response = response;
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > 16 * 1024 {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let code = serde_json::from_slice::<Body>(&body)
        .ok()
        .map(|body| body.error.code)
        .filter(|code| is_error_code(code));
    UploadError::BlobRejected {
        request,
        status,
        code,
    }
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

fn validate(r: &AttachmentRef) -> Result<(), UploadError> {
    check_limits(&[AttachmentSize {
        kind: r.kind,
        name: &r.name,
        bytes: r.bytes,
    }])?;
    Ok(())
}

#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;
