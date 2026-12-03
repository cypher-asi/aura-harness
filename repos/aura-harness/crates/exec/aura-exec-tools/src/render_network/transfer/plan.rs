//! What a transfer is made of: the upload Render is asked for, the plan
//! it answers with, and a job's output files.
//!
//! Render's transfer endpoints aren't published, so these shapes are the
//! design's (`docs/render-network-and-vault.md`, "Timeouts and sizes"):
//! an upload in presigned parts of at most 64 MiB, finished with each
//! part's receipt, and outputs downloaded from presigned URLs. A plan
//! that doesn't fit is refused ([`UploadPlan::check`],
//! [`DownloadPlan::check`]), never guessed around.
//!
//! The URLs are presigned, so they are credentials of a sort: they are
//! never shown to the model, logged, or put in an error.

use super::super::api::Renderer;
use super::super::RenderError;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Largest part of an upload, in bytes.
pub const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;

/// Most parts an upload may have: 100 GB in 64 MiB parts, rounded up.
pub const MAX_PARTS: usize = 1_600;

/// Most output files one download may take.
pub const MAX_OUTPUT_FILES: usize = 10_000;

/// Longest output file name accepted, in bytes.
const MAX_NAME_BYTES: usize = 255;

/// What kind of file a scene is uploaded as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveKind {
    /// A ZIP of the scene and its assets
    Zip,
    /// An Octane ORBX package
    Orbx,
}

/// The upload asked of Render.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadRequest {
    /// The scene's name: the file's, unless the agent gave one
    pub name: String,
    /// Bytes in the archive
    pub size: u64,
    /// The scene's renderer
    pub renderer: Renderer,
    /// Whether it is a ZIP or an ORBX
    pub kind: ArchiveKind,
}

/// One part of an upload: bytes `offset..offset + len` go to `url`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadPart {
    /// Its number, from 1
    pub number: u32,
    /// The presigned URL it is sent to
    pub url: String,
    /// Where it starts in the file
    pub offset: u64,
    /// How many bytes it holds
    pub len: u64,
}

impl fmt::Debug for UploadPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadPart")
            .field("number", &self.number)
            .field("url", &"***")
            .field("offset", &self.offset)
            .field("len", &self.len)
            .finish()
    }
}

/// Where Render wants an upload's parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadPlan {
    /// The upload's id, for [`super::super::RenderApi::finish_upload`]
    pub upload_id: String,
    /// The parts, in order
    pub parts: Vec<UploadPart>,
}

/// What a part's store answered once it took the part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartReceipt {
    /// The part's number
    pub number: u32,
    /// The store's ETag for it
    pub etag: String,
}

/// One file a job made.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputFile {
    /// Its file name: one plain path component
    pub name: String,
    /// Its size in bytes, when Render says
    pub size: Option<u64>,
    /// The presigned URL it is downloaded from
    pub url: String,
    /// The frame it is, when Render says
    pub frame: Option<u32>,
    /// Whether it is approved, so it may be downloaded
    pub approved: bool,
}

impl fmt::Debug for OutputFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutputFile")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("url", &"***")
            .field("frame", &self.frame)
            .field("approved", &self.approved)
            .finish()
    }
}

/// The files a download takes, for one job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadPlan {
    /// The job
    pub job_id: String,
    /// Its approved files to fetch
    pub files: Vec<OutputFile>,
}

fn bad(call: &'static str, reason: impl Into<String>) -> RenderError {
    RenderError::BadResponse {
        call,
        reason: reason.into(),
    }
}

impl UploadPlan {
    /// Whether this plan uploads a file of `size` bytes as the design
    /// expects: an id, parts numbered from 1 that follow each other with
    /// no gap or overlap, cover the file, are at most [`MAX_PART_BYTES`]
    /// each, and go to `https` URLs (or the stand-ins tests use).
    ///
    /// # Errors
    /// [`RenderError::BadResponse`] naming the first rule broken.
    pub fn check(&self, size: u64) -> Result<(), RenderError> {
        const CALL: &str = "start upload";
        if self.upload_id.trim().is_empty() {
            return Err(bad(CALL, "the upload has no id"));
        }
        if self.parts.is_empty() || self.parts.len() > MAX_PARTS {
            return Err(bad(
                CALL,
                format!("{} parts, expected 1 to {MAX_PARTS}", self.parts.len()),
            ));
        }
        let mut next_offset = 0u64;
        for (index, part) in self.parts.iter().enumerate() {
            let expected = u32::try_from(index + 1).unwrap_or(u32::MAX);
            if part.number != expected {
                return Err(bad(
                    CALL,
                    format!("part {expected} is numbered {}", part.number),
                ));
            }
            if part.offset != next_offset {
                return Err(bad(
                    CALL,
                    format!("part {expected} leaves a gap or overlaps"),
                ));
            }
            if part.len == 0 || part.len > MAX_PART_BYTES {
                return Err(bad(
                    CALL,
                    format!(
                        "part {expected} is {} bytes; parts are 1 byte to 64 MiB",
                        part.len
                    ),
                ));
            }
            check_url(CALL, &part.url)?;
            next_offset = next_offset.saturating_add(part.len);
        }
        if next_offset != size {
            return Err(bad(
                CALL,
                format!("the parts cover {next_offset} bytes of a {size}-byte file"),
            ));
        }
        Ok(())
    }
}

impl DownloadPlan {
    /// Whether every file has a plain name, appears once and has a
    /// usable URL.
    ///
    /// # Errors
    /// [`RenderError::BadResponse`] naming the first file that doesn't.
    pub fn check(&self) -> Result<(), RenderError> {
        const CALL: &str = "job outputs";
        if self.files.len() > MAX_OUTPUT_FILES {
            return Err(bad(
                CALL,
                format!("{} files, at most {MAX_OUTPUT_FILES}", self.files.len()),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for file in &self.files {
            check_output_name(&file.name).map_err(|why| bad(CALL, why))?;
            if !seen.insert(file.name.as_str()) {
                return Err(bad(CALL, format!("{} is listed twice", file.name)));
            }
            check_url(CALL, &file.url)?;
        }
        Ok(())
    }
}

/// Whether `name` can be written as one file in `renders/<job>/`: one
/// plain path component, no separators, no `.` or `..`, no control
/// characters, no leading dot.
///
/// # Errors
/// Why it can't, without the rest of the plan.
pub fn check_output_name(name: &str) -> Result<(), String> {
    let shown: String = name.chars().take(40).collect();
    let plain = !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control);
    if plain {
        Ok(())
    } else {
        Err(format!(
            "output file {shown:?} isn't a plain file name, so it isn't written"
        ))
    }
}

/// Whether `url` is one a transfer may use: `https`, or the in-memory
/// and loopback stand-ins tests drive. Never shown in the error.
fn check_url(call: &'static str, url: &str) -> Result<(), RenderError> {
    let usable = url.starts_with("https://")
        || url.starts_with("mem://")
        || url.starts_with("http://127.0.0.1:")
        || url.starts_with("http://localhost:");
    if usable && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Ok(())
    } else {
        Err(bad(call, "a transfer URL isn't https"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(number: u32, offset: u64, len: u64) -> UploadPart {
        UploadPart {
            number,
            url: format!("https://store.example/p{number}"),
            offset,
            len,
        }
    }

    fn plan(parts: Vec<UploadPart>) -> UploadPlan {
        UploadPlan {
            upload_id: "up-1".to_string(),
            parts,
        }
    }

    #[test]
    fn a_plan_must_cover_the_file_in_order_with_small_parts() {
        let ok = plan(vec![
            part(1, 0, MAX_PART_BYTES),
            part(2, MAX_PART_BYTES, 10),
        ]);
        assert!(ok.check(MAX_PART_BYTES + 10).is_ok());
        let cases = [
            (plan(vec![part(1, 0, 10)]), 11, "cover 10 bytes"),
            (plan(vec![part(1, 0, 5), part(3, 5, 5)]), 10, "numbered 3"),
            (
                plan(vec![part(1, 0, 5), part(2, 4, 6)]),
                10,
                "gap or overlaps",
            ),
            (
                plan(vec![part(1, 0, MAX_PART_BYTES + 1)]),
                MAX_PART_BYTES + 1,
                "64 MiB",
            ),
            (plan(Vec::new()), 0, "0 parts"),
        ];
        for (plan, size, expected) in cases {
            let error = plan.check(size).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn a_plain_http_url_is_refused_without_being_shown() {
        let mut bad_url = plan(vec![part(1, 0, 4)]);
        bad_url.parts[0].url = "http://store.example/secret-signature".to_string();
        let error = bad_url.check(4).unwrap_err().to_string();
        assert!(
            error.contains("isn't https") && !error.contains("secret"),
            "{error}"
        );
        assert!(!format!("{bad_url:?}").contains("secret"));
    }

    #[test]
    fn output_names_must_be_one_plain_component() {
        for name in ["frame_0001.exr", "beauty.0001.png"] {
            assert!(check_output_name(name).is_ok(), "{name}");
        }
        for name in [
            "", "../x.png", "a/b.png", "a\\b.png", ".hidden", "c:x", "a\u{0}b",
        ] {
            assert!(check_output_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_download_plan_refuses_twice_listed_and_unsafe_files() {
        let file = |name: &str| OutputFile {
            name: name.to_string(),
            size: Some(1),
            url: "https://cdn.example/f".to_string(),
            frame: Some(1),
            approved: true,
        };
        let twice = DownloadPlan {
            job_id: "j".to_string(),
            files: vec![file("a.png"), file("a.png")],
        };
        assert!(twice.check().unwrap_err().to_string().contains("twice"));
        let traversal = DownloadPlan {
            job_id: "j".to_string(),
            files: vec![file("../../etc/passwd")],
        };
        assert!(traversal.check().is_err());
    }

    #[test]
    fn plans_round_trip_through_json() {
        let original = plan(vec![part(1, 0, 4)]);
        let text = serde_json::to_string(&original).unwrap();
        assert_eq!(serde_json::from_str::<UploadPlan>(&text).unwrap(), original);
    }
}
