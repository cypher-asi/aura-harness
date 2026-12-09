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
    pub(super) fn from_root(root: &std::path::Path) -> Result<Self, &'static str> {
        use std::fs;

        let unreadable = "cannot read <data dir>/private-blob.token; ask the hub operator to provision private attachment storage";
        let path = root.parent().ok_or(unreadable)?.join(TOKEN_FILE);
        let entry = fs::symlink_metadata(&path).map_err(|_| unreadable)?;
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
            return Err(UploadError::Blob("PUT rejected"));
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
            _ => return Err(UploadError::Blob("GET rejected")),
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
