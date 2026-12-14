//! Private asset calls between the hub and one authenticated workspace.
//! No paths or payloads are passed through the mesh mail channel.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::io;

mod workspace;
pub use workspace::execute;

/// Maximum raw part, below a MiB including base64 and JSON framing.
pub const PART: usize = 512 * 1024;
/// Maximum total selected bytes per bundle.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024 * 1024;

/// A file's expected identity (and, after installation, its measured identity).
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Asset {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// Exactly one operation on an ignored regular file in the pinned workspace.
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Inspect {
        path: String,
    },
    Read {
        path: String,
        offset: u64,
    },
    Begin {
        file: Asset,
    },
    Append {
        file: Asset,
        offset: u64,
        data: String,
    },
    Finish {
        file: Asset,
    },
}

/// A transfer offset is never evidence of delivery. Only Finish returns
/// the identity re-read at the final destination.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Identity { file: Asset },
    Part { data: String },
    Offset { offset: u64 },
}

/// Encode one part for the authenticated JSON endpoint.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Decode one bounded part. Reject trailing or oversized input.
/// # Errors
/// Invalid base64 or decoded length.
pub fn decode(data: &str) -> io::Result<Vec<u8>> {
    if data.len() <= PART.div_ceil(3) * 4 {
        if let Ok(bytes) = STANDARD.decode(data) {
            if !bytes.is_empty() && bytes.len() <= PART {
                return Ok(bytes);
            }
        }
    }
    Err(io::Error::other("invalid asset part"))
}
