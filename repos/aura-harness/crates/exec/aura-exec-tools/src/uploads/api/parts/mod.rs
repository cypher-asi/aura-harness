//! A file of any size in aura-api's uploads store.
//!
//! One request to aura-api carries at most [`PART_BYTES`] (a Vercel
//! Function takes and returns no more than 4.5 MB), so a file up to that
//! goes whole (`PUT /v1/uploads/{upload id}/{name}`), and a larger one
//! goes as parts of [`PART_BYTES`] with a manifest written last
//! (`.../parts/{n}` and `.../manifest`), as media does. Files have no
//! size limit (the user's decision; see `aura_core_types::attachments`),
//! so there is no cap on how many parts a file has.
//!
//! ## Invariants
//!
//! - Neither direction holds a whole file in memory: one part at a time
//!   is read from disk or written to it.
//! - A fetched file lands at its destination only whole: it is written
//!   beside it under a temporary name, its size (and, in parts, its
//!   SHA-256) checked, then renamed into place. A failed fetch leaves
//!   nothing behind.
//! - The token is asked of [`SignIn`](super::SignIn) for each call, so a
//!   long transfer outlives one token, and it is never logged or put in
//!   an error.

#[cfg(test)]
mod tests;

use super::media::{hex, partial_path, read_chunk, PART_BYTES};
use super::{read_small, rejected, validate, Signed, UploadApi};
use crate::uploads::UploadError;
use aura_core_types::attachments::AttachmentRef;
use reqwest::{header, StatusCode};
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio::io::AsyncWriteExt;

/// aura-api's manifest of an upload kept in parts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(in crate::uploads) struct Manifest {
    /// The whole file's size
    pub(in crate::uploads) bytes: u64,
    /// The SHA-256 of the whole file, in hex
    pub(in crate::uploads) sha256: String,
    part_bytes: u64,
    parts: u64,
}

impl Manifest {
    /// Whether `reference` can be fetched by it: its size, parts that
    /// add up to it, each small enough for one request, a SHA-256 in hex.
    fn serves(&self, reference: &AttachmentRef) -> bool {
        self.bytes == reference.bytes
            && self.part_bytes > 0
            && self.part_bytes <= PART_BYTES
            && self.parts == self.bytes.div_ceil(self.part_bytes)
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// The size of part `part`.
    fn part_len(&self, part: u64) -> u64 {
        self.part_bytes
            .min(self.bytes.saturating_sub(part * self.part_bytes))
    }
}

impl UploadApi {
    /// Put the file at `path` as `reference`'s durable copy: whole when
    /// it fits one request, else in parts. Parts already complete at
    /// aura-api are not sent again.
    pub(in crate::uploads) async fn put_file(
        &self,
        reference: &AttachmentRef,
        path: &Path,
    ) -> Result<Signed<()>, UploadError> {
        validate(reference)?;
        if reference.bytes <= PART_BYTES {
            let bytes = read_whole(path, reference.bytes).await?;
            return self.put(reference, &bytes).await;
        }
        match self.upload_manifest(reference).await? {
            Signed::NotSignedIn => return Ok(Signed::NotSignedIn),
            Signed::Done(Some(_)) => return Ok(Signed::Done(())),
            Signed::Done(None) => {}
        }
        let mut file = tokio::fs::File::open(path)
            .await
            .map_err(|e| UploadError::io(path, e))?;
        let mut hasher = Sha256::new();
        let mut sent = 0_u64;
        for part in 0..reference.bytes.div_ceil(PART_BYTES) {
            let chunk = read_chunk(&mut file, path, PART_BYTES).await?;
            hasher.update(&chunk);
            sent += chunk.len() as u64;
            if self.put_upload_part(reference, part, chunk).await? == Signed::NotSignedIn {
                return Ok(Signed::NotSignedIn);
            }
        }
        if sent != reference.bytes || !read_chunk(&mut file, path, 1).await?.is_empty() {
            return Err(UploadError::Api("the file changed while it was sent"));
        }
        self.put_upload_manifest(reference, &hex(&hasher.finalize()))
            .await
    }

    /// The manifest of `reference`'s copy in parts; `None` when aura-api
    /// keeps none (it may still keep the file whole), or one that doesn't
    /// serve this reference.
    pub(in crate::uploads) async fn upload_manifest(
        &self,
        reference: &AttachmentRef,
    ) -> Result<Signed<Option<Manifest>>, UploadError> {
        validate(reference)?;
        let Some(auth) = self.authorization().await? else {
            return Ok(Signed::NotSignedIn);
        };
        let response = self
            .0
            .client
            .get(self.upload_url(reference, &["manifest"])?)
            .header(header::AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        match response.status() {
            // Also what an aura-api from before parts answers.
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Ok(Signed::Done(None)),
            StatusCode::OK => {
                let manifest = read_small(response)
                    .await
                    .and_then(|body| serde_json::from_slice::<Manifest>(&body).ok())
                    .filter(|manifest| manifest.serves(reference))
                    .ok_or(UploadError::Api("invalid upload manifest"))?;
                Ok(Signed::Done(Some(manifest)))
            }
            _ => Err(rejected("download", response).await),
        }
    }

    /// Fetch `reference`'s durable copy into `dest`, whole or not at
    /// all. `false` when aura-api keeps none.
    pub(in crate::uploads) async fn fetch_file(
        &self,
        reference: &AttachmentRef,
        dest: &Path,
    ) -> Result<Signed<bool>, UploadError> {
        let manifest = match self.upload_manifest(reference).await? {
            Signed::NotSignedIn => return Ok(Signed::NotSignedIn),
            Signed::Done(manifest) => manifest,
        };
        let partial = partial_path(dest);
        let fetched = match &manifest {
            Some(manifest) => self.fetch_upload_parts(reference, manifest, &partial).await,
            None => self.fetch_whole(reference, &partial).await,
        };
        match fetched {
            Ok(Signed::Done(true)) => {
                tokio::fs::rename(&partial, dest)
                    .await
                    .map_err(|e| UploadError::io(dest, e))?;
                Ok(Signed::Done(true))
            }
            other => {
                // Nothing half-written is left.
                let _ = tokio::fs::remove_file(&partial).await;
                other
            }
        }
    }

    /// Write every part `manifest` names to `partial`, checked against
    /// its sizes and SHA-256.
    async fn fetch_upload_parts(
        &self,
        reference: &AttachmentRef,
        manifest: &Manifest,
        partial: &Path,
    ) -> Result<Signed<bool>, UploadError> {
        let mut file = create(partial).await?;
        let mut hasher = Sha256::new();
        for part in 0..manifest.parts {
            let Some(auth) = self.authorization().await? else {
                return Ok(Signed::NotSignedIn);
            };
            let response = self
                .0
                .client
                .get(self.upload_url(reference, &["parts", &part.to_string()])?)
                .header(header::AUTHORIZATION, auth)
                .send()
                .await
                .map_err(|e| self.unreachable(&e))?;
            if response.status() != StatusCode::OK {
                return Err(rejected("download", response).await);
            }
            let wanted = manifest.part_len(part);
            let written =
                write_body(response, &mut file, partial, wanted, Some(&mut hasher)).await?;
            if written != wanted {
                return Err(UploadError::Api(
                    "an upload's part isn't the size its manifest gives",
                ));
            }
        }
        file.flush()
            .await
            .map_err(|e| UploadError::io(partial, e))?;
        if !hex(&hasher.finalize()).eq_ignore_ascii_case(&manifest.sha256) {
            return Err(UploadError::Api(
                "the upload's bytes don't match its SHA-256",
            ));
        }
        Ok(Signed::Done(true))
    }

    /// Write `reference`'s copy kept whole to `partial`, as it streams.
    async fn fetch_whole(
        &self,
        reference: &AttachmentRef,
        partial: &Path,
    ) -> Result<Signed<bool>, UploadError> {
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
            StatusCode::NOT_FOUND => return Ok(Signed::Done(false)),
            StatusCode::OK => {}
            _ => return Err(rejected("download", response).await),
        }
        let mut file = create(partial).await?;
        let written = write_body(response, &mut file, partial, reference.bytes, None).await?;
        file.flush()
            .await
            .map_err(|e| UploadError::io(partial, e))?;
        if written != reference.bytes {
            return Err(UploadError::Api("original size mismatch"));
        }
        Ok(Signed::Done(true))
    }

    async fn put_upload_part(
        &self,
        reference: &AttachmentRef,
        part: u64,
        chunk: Vec<u8>,
    ) -> Result<Signed<()>, UploadError> {
        let len = chunk.len() as u64;
        let Some(auth) = self.authorization().await? else {
            return Ok(Signed::NotSignedIn);
        };
        let response = self
            .0
            .client
            .put(self.upload_url(reference, &["parts", &part.to_string()])?)
            .header(header::AUTHORIZATION, auth)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(chunk)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if !response.status().is_success() {
            return Err(rejected("upload", response).await);
        }
        let receipt = read_small(response)
            .await
            .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok());
        match receipt.and_then(|receipt| receipt["bytes"].as_u64()) {
            Some(bytes) if bytes == len => Ok(Signed::Done(())),
            _ => Err(UploadError::Api("invalid upload part receipt")),
        }
    }

    async fn put_upload_manifest(
        &self,
        reference: &AttachmentRef,
        sha256: &str,
    ) -> Result<Signed<()>, UploadError> {
        let Some(auth) = self.authorization().await? else {
            return Ok(Signed::NotSignedIn);
        };
        let body = serde_json::json!({ "bytes": reference.bytes, "sha256": sha256 });
        let response = self
            .0
            .client
            .put(self.upload_url(reference, &["manifest"])?)
            .header(header::AUTHORIZATION, auth)
            .json(&body)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if !response.status().is_success() {
            return Err(rejected("upload", response).await);
        }
        Ok(Signed::Done(()))
    }
}

/// The file at `path`, which must be exactly `bytes` long and fit one
/// request.
async fn read_whole(path: &Path, bytes: u64) -> Result<Vec<u8>, UploadError> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|e| UploadError::io(path, e))?;
    let data = read_chunk(&mut file, path, bytes.saturating_add(1)).await?;
    if data.len() as u64 != bytes {
        return Err(UploadError::Api("original size mismatch"));
    }
    Ok(data)
}

/// A new file at `path`, its folder made if needed.
async fn create(path: &Path) -> Result<tokio::fs::File, UploadError> {
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(|e| UploadError::io(folder, e))?;
    }
    tokio::fs::File::create(path)
        .await
        .map_err(|e| UploadError::io(path, e))
}

/// Append `response`'s body to `file` (at `path`) as it streams, at most
/// `most` bytes of it, feeding `hasher`. Returns how many were written.
async fn write_body(
    mut response: reqwest::Response,
    file: &mut tokio::fs::File,
    path: &Path,
    most: u64,
    mut hasher: Option<&mut Sha256>,
) -> Result<u64, UploadError> {
    let mut written = 0_u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| UploadError::Api("the download broke off"))?
    {
        written += chunk.len() as u64;
        if written > most {
            return Err(UploadError::Api("original size mismatch"));
        }
        if let Some(hasher) = hasher.as_deref_mut() {
            hasher.update(&chunk);
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| UploadError::io(path, e))?;
    }
    Ok(written)
}
