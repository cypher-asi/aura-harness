//! Generating media through aura-gateway: images, videos and 3D models,
//! for the `generate_image`, `generate_video` and `generate_3d_model`
//! tools. The gateway already runs the providers (OpenAI GPT Image or
//! Gemini for images, Veo 3.1 Fast or Seedance for video, Tripo for
//! image-to-3D) and keeps each result at a public URL; this calls its
//! streaming routes signed in as the user and downloads the result.
//!
//! ## Invariants
//!
//! - The zID token goes to the gateway only, asked of [`SignIn`] for
//!   each call, sent as a sensitive header and never logged or put in an
//!   error. The asset is downloaded without it.
//! - Redirects to the gateway are never followed; an asset follows at
//!   most three, all `https` (or `http` on a loopback host, for tests).
//! - Nothing waits forever: connecting has [`CONNECT_TIMEOUT`], the
//!   stream may go quiet for at most [`STREAM_IDLE_TIMEOUT`], and a
//!   generation takes at most [`GENERATION_TIMEOUT`].
//! - A download lands at its destination only whole, at most
//!   [`MAX_ASSET_BYTES`]: it is written beside it under a temporary name
//!   and renamed into place.

mod request;
#[cfg(test)]
mod tests;

pub use request::{
    file_stem, format_of_url, parse_args, parse_frame, pop_frame, GenerationArgs, GenerationKind,
    StreamEvent,
};

use crate::uploads::{SignIn, MAX_MEDIA_BYTES};
use reqwest::{header, redirect, Client, Url};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use zeroize::Zeroizing;

/// Longest connecting to the gateway or an asset's host may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Longest the gateway's stream may say nothing; image models have been
/// seen quiet for just over two minutes before finishing.
pub const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Longest one generation may take, a video's included.
pub const GENERATION_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// Longest downloading an asset may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The largest asset downloaded: what the media store keeps.
pub const MAX_ASSET_BYTES: u64 = MAX_MEDIA_BYTES;

/// Largest error body read from the gateway.
const MAX_ERROR_BODY: usize = 16 * 1024;

/// Why media could not be generated. No variant carries the token.
#[derive(Debug, thiserror::Error)]
pub enum GenerationError {
    /// Nobody is signed in with zID
    #[error("sign in to zID to generate media")]
    NotSignedIn,
    /// The gateway couldn't be reached or broke off
    #[error("aura-gateway at {origin} could not be reached or broke off")]
    Unreachable {
        /// The gateway's origin
        origin: String,
    },
    /// The gateway refused the request
    #[error("aura-gateway refused the generation (HTTP {status}): {message}")]
    Refused {
        /// Its status
        status: u16,
        /// What it said
        message: String,
    },
    /// The provider failed
    #[error("the generation failed ({code}): {message}")]
    Failed {
        /// The gateway's code
        code: String,
        /// What it said
        message: String,
    },
    /// The stream went quiet, or the generation ran out of time
    #[error("the generation took too long ({0})")]
    TimedOut(&'static str),
    /// The stream ended without a result
    #[error("aura-gateway's stream ended without a result")]
    NoResult,
    /// The asset's URL can't be downloaded from
    #[error("the result's URL is not one Aura downloads from")]
    BadAssetUrl,
    /// The asset couldn't be downloaded
    #[error("the result could not be downloaded: {0}")]
    Download(String),
    /// The asset is over [`MAX_ASSET_BYTES`]
    #[error("the result is larger than the 256 MiB Aura keeps")]
    TooLarge,
    /// Writing the asset failed
    #[error("{}: {source}", path.display())]
    Io {
        /// The file
        path: PathBuf,
        /// What failed
        source: std::io::Error,
    },
}

/// aura-gateway's generation routes, signed in through a [`SignIn`].
/// Cheap to clone.
#[derive(Clone)]
pub struct GenerationApi(Arc<Inner>);

struct Inner {
    gateway: Client,
    assets: Client,
    origin: Url,
    sign_in: Arc<dyn SignIn>,
}

impl std::fmt::Debug for GenerationApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GenerationApi")
            .field("origin", &self.0.origin.as_str())
            .finish_non_exhaustive()
    }
}

impl GenerationApi {
    /// The gateway at `origin`, signed in through `sign_in`.
    ///
    /// # Errors
    /// [`GenerationError::BadAssetUrl`] never; [`GenerationError::Unreachable`]
    /// for an origin that isn't a URL or a client that can't be built.
    pub fn new(origin: &str, sign_in: Arc<dyn SignIn>) -> Result<Self, GenerationError> {
        let unreachable = || GenerationError::Unreachable {
            origin: origin.to_string(),
        };
        let origin = Url::parse(origin.trim()).map_err(|_| unreachable())?;
        let gateway = Client::builder()
            .redirect(redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| unreachable())?;
        let assets = Client::builder()
            .redirect(redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 3 && is_download_url(attempt.url()) {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(DOWNLOAD_TIMEOUT)
            .build()
            .map_err(|_| unreachable())?;
        Ok(Self(Arc::new(Inner {
            gateway,
            assets,
            origin,
            sign_in,
        })))
    }

    fn origin(&self) -> String {
        self.0.origin.as_str().trim_end_matches('/').to_string()
    }

    /// Generate what `args` asks for, with `image` as a 3D model's source
    /// (an `https` URL or a `data:` URL), and give the result's URL.
    ///
    /// # Errors
    /// As [`GenerationError`] says: no sign-in, the gateway's refusal, the
    /// provider's failure, a stream that went quiet or ended early.
    pub async fn generate(
        &self,
        args: &GenerationArgs,
        image: Option<String>,
    ) -> Result<String, GenerationError> {
        let mut body = args.body.clone();
        if let Some(image) = image {
            body["imageUrl"] = serde_json::json!(image);
        }
        let auth = self.authorization().await?;
        let url = self
            .0
            .origin
            .join(args.kind.route())
            .map_err(|_| self.unreachable())?;
        let response = tokio::time::timeout(
            CONNECT_TIMEOUT * 3,
            self.0
                .gateway
                .post(url)
                .header(header::AUTHORIZATION, auth)
                .header(header::ACCEPT, "text/event-stream")
                .json(&body)
                .send(),
        )
        .await
        .map_err(|_| GenerationError::TimedOut("aura-gateway did not answer"))?
        .map_err(|_| self.unreachable())?;
        if !response.status().is_success() {
            return Err(refused(response).await);
        }
        tokio::time::timeout(GENERATION_TIMEOUT, self.read_stream(args.kind, response))
            .await
            .map_err(|_| GenerationError::TimedOut("over 20 minutes"))?
    }

    /// Read the gateway's stream for `kind` until it finishes.
    async fn read_stream(
        &self,
        kind: GenerationKind,
        mut response: reqwest::Response,
    ) -> Result<String, GenerationError> {
        let mut buffer = String::new();
        let mut pending = Vec::new();
        loop {
            let chunk = tokio::time::timeout(STREAM_IDLE_TIMEOUT, response.chunk())
                .await
                .map_err(|_| GenerationError::TimedOut("the stream went quiet"))?
                .map_err(|_| self.unreachable())?;
            let Some(chunk) = chunk else {
                return Err(GenerationError::NoResult);
            };
            pending.extend_from_slice(&chunk);
            // Keep a character split between chunks for the next one.
            let valid = match std::str::from_utf8(&pending) {
                Ok(text) => text.len(),
                Err(e) => e.valid_up_to(),
            };
            buffer.push_str(&String::from_utf8_lossy(&pending[..valid]));
            pending.drain(..valid);
            while let Some(frame) = pop_frame(&mut buffer) {
                match parse_frame(kind, &frame) {
                    Some(StreamEvent::Completed(url)) => return Ok(url),
                    Some(StreamEvent::Failed { code, message }) => {
                        return Err(GenerationError::Failed { code, message })
                    }
                    Some(StreamEvent::Progress(message)) => {
                        tracing::debug!(kind = kind.tool_name(), %message, "generation progress");
                    }
                    None => {}
                }
            }
        }
    }

    /// Download the asset at `url` to `dest`, whole or not at all.
    /// Returns its size.
    ///
    /// # Errors
    /// [`GenerationError::BadAssetUrl`] for a URL that isn't `https`,
    /// [`GenerationError::TooLarge`] past [`MAX_ASSET_BYTES`], else why
    /// it couldn't be downloaded or written.
    pub async fn download(&self, url: &str, dest: &Path) -> Result<u64, GenerationError> {
        let url = Url::parse(url).map_err(|_| GenerationError::BadAssetUrl)?;
        if !is_download_url(&url) {
            return Err(GenerationError::BadAssetUrl);
        }
        let response = self
            .0
            .assets
            .get(url)
            .send()
            .await
            .map_err(|e| GenerationError::Download(download_why(&e)))?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(GenerationError::Download(format!("HTTP {status}")));
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_ASSET_BYTES)
        {
            return Err(GenerationError::TooLarge);
        }
        let partial = partial_path(dest);
        let written = write_body(response, &partial).await;
        match written {
            Ok(bytes) => {
                tokio::fs::rename(&partial, dest)
                    .await
                    .map_err(|source| io(dest, source))?;
                Ok(bytes)
            }
            Err(error) => {
                // Nothing half-written is left; a failed removal leaves a
                // hidden `.partial` file only.
                let _ = tokio::fs::remove_file(&partial).await;
                Err(error)
            }
        }
    }

    /// The `Authorization` header for the user signed in now.
    async fn authorization(&self) -> Result<header::HeaderValue, GenerationError> {
        let token = self.0.sign_in.bearer().await;
        let token = token
            .filter(|token| !token.trim().is_empty())
            .ok_or(GenerationError::NotSignedIn)?;
        let value = Zeroizing::new(format!("Bearer {}", token.trim()));
        let mut header =
            header::HeaderValue::from_str(&value).map_err(|_| GenerationError::NotSignedIn)?;
        header.set_sensitive(true);
        Ok(header)
    }

    fn unreachable(&self) -> GenerationError {
        GenerationError::Unreachable {
            origin: self.origin(),
        }
    }
}

/// Whether an asset may be downloaded from `url`: `https`, or `http` on
/// a loopback host.
fn is_download_url(url: &Url) -> bool {
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    url.scheme() == "https" || (loopback && url.scheme() == "http")
}

/// Write `response`'s body to `path`, at most [`MAX_ASSET_BYTES`].
async fn write_body(mut response: reqwest::Response, path: &Path) -> Result<u64, GenerationError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| io(parent, source))?;
    }
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|source| io(path, source))?;
    let mut written = 0u64;
    let started = Instant::now();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| GenerationError::Download(download_why(&e)))?
    {
        written += chunk.len() as u64;
        if written > MAX_ASSET_BYTES {
            return Err(GenerationError::TooLarge);
        }
        file.write_all(&chunk)
            .await
            .map_err(|source| io(path, source))?;
    }
    file.flush().await.map_err(|source| io(path, source))?;
    tracing::debug!(
        bytes = written,
        secs = started.elapsed().as_secs(),
        "asset downloaded"
    );
    Ok(written)
}

/// Where a download of `dest` is written until it is whole: beside it,
/// hidden, under a name of its own.
fn partial_path(dest: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(dest.file_name().unwrap_or_default());
    name.push(format!(".{}.partial", uuid::Uuid::new_v4().simple()));
    dest.with_file_name(name)
}

fn io(path: &Path, source: std::io::Error) -> GenerationError {
    GenerationError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn download_why(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "it took too long".to_string()
    } else {
        "the connection failed".to_string()
    }
}

/// What the gateway said when it refused a request: its status and, when
/// it gave one, its error message, cut to one short line.
async fn refused(response: reqwest::Response) -> GenerationError {
    let status = response.status().as_u16();
    let body = response.bytes().await.unwrap_or_default();
    let body = &body[..body.len().min(MAX_ERROR_BODY)];
    let json: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let message = json["error"]["message"]
        .as_str()
        .or_else(|| json["message"].as_str())
        .or_else(|| json["error"].as_str())
        .unwrap_or("no reason given");
    let message: String = message
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    GenerationError::Refused { status, message }
}
