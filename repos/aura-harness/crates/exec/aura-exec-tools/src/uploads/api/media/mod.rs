//! Generated media in aura-api's media store (`/v1/media/{media_id}/
//! {name}`, `repos/aura-api` README, Media): video, sound, images and
//! glTF models, kept per user so any of their devices can play them.
//!
//! A Vercel Function takes and returns at most 4.5 MB a request, so a
//! file goes up and comes back as parts of [`PART_BYTES`], and a
//! manifest, written last, seals it.
//!
//! ## Invariants
//!
//! - Only a file whose extension and first bytes agree on a
//!   [`MediaFormat`] is published, at most [`MAX_MEDIA_BYTES`].
//! - Neither direction holds a whole file in memory: a part at a time is
//!   read from disk or written to it.
//! - A fetched file lands at its destination only whole: it is written
//!   beside it under a temporary name, each part checked against the
//!   manifest's sizes and the whole against its SHA-256, then renamed
//!   into place. A failed fetch leaves nothing behind.
//! - As for uploads, the token is asked of [`SignIn`](super::SignIn) for
//!   each call and never logged or put in an error.

#[cfg(test)]
mod tests;

use super::{read_small, rejected, UploadApi};
use crate::uploads::UploadError;
use aura_core_types::attachments::{sanitize_file_name, UploadId};
use aura_core_types::media::{MediaFormat, MediaLink};
use reqwest::{header, StatusCode, Url};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The largest media file aura-api keeps: 256 MiB.
pub const MAX_MEDIA_BYTES: u64 = 256 * 1024 * 1024;

/// The size of every part but the last, as aura-api takes them.
pub const PART_BYTES: u64 = 4 * 1024 * 1024;

/// The most parts a media file has.
const MAX_PARTS: u64 = MAX_MEDIA_BYTES / PART_BYTES;

/// A media file kept in aura-api's media store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedMedia {
    /// The link that plays it
    pub link: MediaLink,
    /// What it is
    pub format: MediaFormat,
    /// Its size
    pub bytes: u64,
}

/// aura-api's manifest of complete media.
#[derive(Debug, serde::Deserialize)]
struct Manifest {
    bytes: u64,
    sha256: String,
    part_bytes: u64,
    parts: u64,
}

impl Manifest {
    /// Whether the manifest can be fetched by: within the limits, its
    /// parts adding up to its bytes, a SHA-256 in hex.
    fn is_sound(&self) -> bool {
        let parts_add_up = self.part_bytes > 0
            && self.part_bytes <= PART_BYTES
            && self.parts == self.bytes.div_ceil(self.part_bytes);
        self.bytes > 0
            && self.bytes <= MAX_MEDIA_BYTES
            && parts_add_up
            && self.parts <= MAX_PARTS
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
    /// Keep the media file at `path` in aura-api's media store, under a
    /// new id made at `now_ms` and its sanitized file name.
    ///
    /// # Errors
    /// [`UploadError::NotMedia`] for a file that isn't media,
    /// [`UploadError::MediaTooLarge`] past [`MAX_MEDIA_BYTES`],
    /// [`UploadError::SignInNeeded`] without a ZID sign-in, and aura-api's
    /// and the disk's errors as uploads have them.
    pub async fn publish_media(
        &self,
        path: &Path,
        now_ms: u64,
    ) -> Result<PublishedMedia, UploadError> {
        let (format, mut file, bytes) = open_media(path).await?;
        let name = path
            .file_name()
            .map(|name| sanitize_file_name(&name.to_string_lossy()))
            .ok_or_else(|| UploadError::NotMedia {
                path: path.to_path_buf(),
            })?;
        let link = MediaLink::new(UploadId::generate(now_ms), &name)
            .ok_or(UploadError::BadName { name })?;
        let mut hasher = Sha256::new();
        let mut sent = 0u64;
        for part in 0..bytes.div_ceil(PART_BYTES) {
            let chunk = read_chunk(&mut file, path, PART_BYTES).await?;
            if part == 0 && !format.matches(&chunk) {
                return Err(UploadError::NotMedia {
                    path: path.to_path_buf(),
                });
            }
            hasher.update(&chunk);
            sent += chunk.len() as u64;
            self.put_part(&link, part, chunk).await?;
        }
        if sent != bytes || !read_chunk(&mut file, path, 1).await?.is_empty() {
            return Err(UploadError::Api("the file changed while it was sent"));
        }
        let sha256 = hex(&hasher.finalize());
        self.put_manifest(&link, format, (bytes, &sha256)).await?;
        Ok(PublishedMedia {
            link,
            format,
            bytes,
        })
    }

    /// Fetch the media `link` names into `dest`, whole or not at all.
    /// Returns its size.
    ///
    /// # Errors
    /// [`UploadError::SignInNeeded`] without a ZID sign-in,
    /// [`UploadError::Api`] for a manifest or part that doesn't add up,
    /// and aura-api's and the disk's errors as uploads have them.
    pub async fn fetch_media(&self, link: &MediaLink, dest: &Path) -> Result<u64, UploadError> {
        let manifest = self.manifest(link).await?;
        let partial = partial_path(dest);
        let fetched = self.fetch_parts(link, &manifest, &partial).await;
        if let Err(error) = fetched {
            // Nothing half-written is left; the error says what failed.
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
        tokio::fs::rename(&partial, dest)
            .await
            .map_err(|e| UploadError::io(dest, e))?;
        Ok(manifest.bytes)
    }

    /// Write every part of `link` to `partial`, checking them against
    /// `manifest`.
    async fn fetch_parts(
        &self,
        link: &MediaLink,
        manifest: &Manifest,
        partial: &Path,
    ) -> Result<(), UploadError> {
        if let Some(folder) = partial.parent() {
            tokio::fs::create_dir_all(folder)
                .await
                .map_err(|e| UploadError::io(folder, e))?;
        }
        let mut file = tokio::fs::File::create(partial)
            .await
            .map_err(|e| UploadError::io(partial, e))?;
        let mut hasher = Sha256::new();
        for part in 0..manifest.parts {
            let bytes = self.get_part(link, part, manifest.part_len(part)).await?;
            hasher.update(&bytes);
            file.write_all(&bytes)
                .await
                .map_err(|e| UploadError::io(partial, e))?;
        }
        file.flush()
            .await
            .map_err(|e| UploadError::io(partial, e))?;
        if !hex(&hasher.finalize()).eq_ignore_ascii_case(&manifest.sha256) {
            return Err(UploadError::Api(
                "the media's bytes don't match its SHA-256",
            ));
        }
        Ok(())
    }

    async fn put_part(
        &self,
        link: &MediaLink,
        part: u64,
        chunk: Vec<u8>,
    ) -> Result<(), UploadError> {
        let len = chunk.len() as u64;
        let auth = self
            .authorization()
            .await?
            .ok_or(UploadError::SignInNeeded)?;
        let response = self
            .0
            .client
            .put(self.media_url(link, Some(part))?)
            .header(header::AUTHORIZATION, auth)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(chunk)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if !response.status().is_success() {
            return Err(rejected("media upload", response).await);
        }
        let receipt = read_small(response)
            .await
            .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok());
        match receipt.and_then(|receipt| receipt["bytes"].as_u64()) {
            Some(bytes) if bytes == len => Ok(()),
            _ => Err(UploadError::Api("invalid media part receipt")),
        }
    }

    async fn put_manifest(
        &self,
        link: &MediaLink,
        format: MediaFormat,
        (bytes, sha256): (u64, &str),
    ) -> Result<(), UploadError> {
        let auth = self
            .authorization()
            .await?
            .ok_or(UploadError::SignInNeeded)?;
        let body = serde_json::json!({
            "bytes": bytes,
            "content_type": format.content_type(),
            "sha256": sha256,
        });
        let response = self
            .0
            .client
            .put(self.media_url(link, None)?)
            .header(header::AUTHORIZATION, auth)
            .json(&body)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if !response.status().is_success() {
            return Err(rejected("media upload", response).await);
        }
        Ok(())
    }

    async fn manifest(&self, link: &MediaLink) -> Result<Manifest, UploadError> {
        let auth = self
            .authorization()
            .await?
            .ok_or(UploadError::SignInNeeded)?;
        let response = self
            .0
            .client
            .get(self.media_url(link, None)?)
            .header(header::AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if response.status() != StatusCode::OK {
            return Err(rejected("media download", response).await);
        }
        read_small(response)
            .await
            .and_then(|body| serde_json::from_slice::<Manifest>(&body).ok())
            .filter(Manifest::is_sound)
            .ok_or(UploadError::Api("invalid media manifest"))
    }

    async fn get_part(
        &self,
        link: &MediaLink,
        part: u64,
        len: u64,
    ) -> Result<Vec<u8>, UploadError> {
        let auth = self
            .authorization()
            .await?
            .ok_or(UploadError::SignInNeeded)?;
        let mut response = self
            .0
            .client
            .get(self.media_url(link, Some(part))?)
            .header(header::AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|e| self.unreachable(&e))?;
        if response.status() != StatusCode::OK {
            return Err(rejected("media download", response).await);
        }
        let mismatch = || UploadError::Api("a media part isn't the size its manifest gives");
        let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| UploadError::Api("the download broke off"))?
        {
            if bytes.len() as u64 + chunk.len() as u64 > len {
                return Err(mismatch());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() as u64 != len {
            return Err(mismatch());
        }
        Ok(bytes)
    }

    /// `/v1/media/<id>/<name>`, or one of its parts.
    fn media_url(&self, link: &MediaLink, part: Option<u64>) -> Result<Url, UploadError> {
        let mut url = self.0.origin.clone();
        let part = part.map(|part| part.to_string());
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| UploadError::Api("invalid aura-api URL"))?;
        segments
            .clear()
            .extend(["v1", "media", link.media_id.as_str(), &link.name]);
        if let Some(part) = &part {
            segments.extend(["parts", part]);
        }
        drop(segments);
        Ok(url)
    }
}

/// The media file at `path`, open, with its format and size; checked to
/// be media by name and within the limit (its signature is checked as
/// its first part is read).
async fn open_media(path: &Path) -> Result<(MediaFormat, tokio::fs::File, u64), UploadError> {
    let not_media = || UploadError::NotMedia {
        path: path.to_path_buf(),
    };
    let format = MediaFormat::of_path(path).ok_or_else(not_media)?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| UploadError::io(path, e))?;
    let meta = file
        .metadata()
        .await
        .map_err(|e| UploadError::io(path, e))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(not_media());
    }
    if meta.len() > MAX_MEDIA_BYTES {
        return Err(UploadError::MediaTooLarge {
            path: path.to_path_buf(),
        });
    }
    Ok((format, file, meta.len()))
}

/// Up to `limit` bytes from `file`, fewer only at its end.
pub(super) async fn read_chunk(
    file: &mut tokio::fs::File,
    path: &Path,
    limit: u64,
) -> Result<Vec<u8>, UploadError> {
    let mut chunk = Vec::with_capacity(usize::try_from(limit).unwrap_or(0));
    (&mut *file)
        .take(limit)
        .read_to_end(&mut chunk)
        .await
        .map_err(|e| UploadError::io(path, e))?;
    Ok(chunk)
}

/// Where a fetch of `dest` is written until it is whole: beside it, under
/// a name of its own, so two fetches of one file never write each other's.
pub(super) fn partial_path(dest: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(dest.file_name().unwrap_or_default());
    name.push(format!(".{}.partial", uuid::Uuid::new_v4().simple()));
    dest.with_file_name(name)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
