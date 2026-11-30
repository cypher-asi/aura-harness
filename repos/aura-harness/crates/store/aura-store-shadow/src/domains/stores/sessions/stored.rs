//! How one session file is kept in its row: [`Stored`], a small manifest
//! that is the row's plain body. A small file is the row itself; a larger
//! one is a blob of 8 MB pieces the row names by hash; one over 50 MB
//! stays a file, and the row keeps its hash and path (D8).
//!
//! The hash of a blob is a keyed hash of its length and its pieces'
//! digests, each a keyed hash too ([`SealCipher::digest`]), so a file of
//! any size is hashed a piece at a time, the hash says nothing without the
//! store key, and any change to the content changes the manifest and so
//! the row's digest.

use crate::domains::blobs::MAX_CHUNK;
use aura_store_db::SealCipher;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Manifest tags; a new layout is a new tag.
const INLINE: u8 = 1;
const BLOB: u8 = 2;
const FILE: u8 = 3;

/// Bytes of a blob manifest before its pieces: tag, hash, length, chunk.
const BLOB_HEAD: usize = 1 + 32 + 8 + 4;

/// Where a blob's hash starts, so it means nothing else.
const HASH_CONTEXT: &[u8] = b"aura session blob v1";

/// Where a value goes by its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most a row holds itself
    pub inline_max: u64,
    /// Bytes of a blob piece, at most [`MAX_CHUNK`]
    pub chunk: u32,
    /// The most a blob holds; a larger value stays a file
    pub file_max: u64,
}

impl Limits {
    /// The real limits: 64 KiB in the row, 8 MB pieces, 50 MB in blobs.
    pub const DEFAULT: Self = Self {
        inline_max: 64 * 1024,
        chunk: MAX_CHUNK,
        file_max: 50 * 1024 * 1024,
    };

    /// Whether these limits make sense: a piece holds more than a row and
    /// no more than a chunk, and a blob at least a piece.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.chunk > 0
            && self.chunk <= MAX_CHUNK
            && self.inline_max < u64::from(self.chunk)
            && self.file_max >= u64::from(self.chunk)
    }
}

/// A blob as its manifest names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub hash: [u8; 32],
    pub len: u64,
    pub chunk: u32,
    /// Each piece's digest, in order: `len / chunk` rounded up
    pub pieces: Vec<[u8; 32]>,
}

/// How a session file is kept: the plain body of its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    /// Small: the content itself
    Inline(Vec<u8>),
    /// In `blobs`, by hash
    Blob(BlobRef),
    /// Over the blob limit: stays a file; `path` is relative to the data
    /// directory
    File {
        hash: [u8; 32],
        len: u64,
        path: String,
    },
}

impl Stored {
    /// The manifest's bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Inline(bytes) => {
                let mut out = Vec::with_capacity(1 + bytes.len());
                out.push(INLINE);
                out.extend_from_slice(bytes);
                out
            }
            Self::Blob(blob) => {
                let mut out = Vec::with_capacity(BLOB_HEAD + 32 * blob.pieces.len());
                out.push(BLOB);
                out.extend_from_slice(&blob.hash);
                out.extend_from_slice(&blob.len.to_be_bytes());
                out.extend_from_slice(&blob.chunk.to_be_bytes());
                for piece in &blob.pieces {
                    out.extend_from_slice(piece);
                }
                out
            }
            Self::File { hash, len, path } => {
                let mut out = Vec::with_capacity(1 + 32 + 8 + path.len());
                out.push(FILE);
                out.extend_from_slice(hash);
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(path.as_bytes());
                out
            }
        }
    }

    /// A manifest back from its bytes.
    ///
    /// # Errors
    /// Why the bytes aren't a manifest.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (&tag, rest) = bytes.split_first().ok_or("an empty manifest")?;
        match tag {
            INLINE => Ok(Self::Inline(rest.to_vec())),
            BLOB => decode_blob(rest).map(Self::Blob),
            FILE => {
                let (hash, rest) = take_hash(rest)?;
                let (len, path) = take_u64(rest)?;
                let path = String::from_utf8(path.to_vec()).map_err(|_| "a path not UTF-8")?;
                Ok(Self::File { hash, len, path })
            }
            other => Err(format!("an unknown manifest tag {other}")),
        }
    }
}

fn decode_blob(rest: &[u8]) -> Result<BlobRef, String> {
    let (hash, rest) = take_hash(rest)?;
    let (len, rest) = take_u64(rest)?;
    let (chunk, rest) = rest
        .split_first_chunk::<4>()
        .ok_or("a short blob manifest")?;
    let chunk = u32::from_be_bytes(*chunk);
    if chunk == 0 || rest.len() % 32 != 0 {
        return Err("a blob manifest of a bad shape".to_string());
    }
    let pieces: Vec<[u8; 32]> = rest.as_chunks::<32>().0.to_vec();
    if u64::try_from(pieces.len()).ok() != Some(len.div_ceil(u64::from(chunk))) {
        return Err(format!(
            "a blob of {len} bytes with {} pieces of {chunk}",
            pieces.len()
        ));
    }
    Ok(BlobRef {
        hash,
        len,
        chunk,
        pieces,
    })
}

fn take_hash(bytes: &[u8]) -> Result<([u8; 32], &[u8]), String> {
    let (hash, rest) = bytes
        .split_first_chunk::<32>()
        .ok_or("a manifest too short for its hash")?;
    Ok((*hash, rest))
}

fn take_u64(bytes: &[u8]) -> Result<(u64, &[u8]), String> {
    let (len, rest) = bytes
        .split_first_chunk::<8>()
        .ok_or("a manifest too short for its length")?;
    Ok((u64::from_be_bytes(*len), rest))
}

/// The hash of a blob of `len` bytes made of `pieces`.
#[must_use]
pub fn blob_hash(cipher: &SealCipher, len: u64, pieces: &[[u8; 32]]) -> [u8; 32] {
    let mut input = Vec::with_capacity(HASH_CONTEXT.len() + 8 + 32 * pieces.len());
    input.extend_from_slice(HASH_CONTEXT);
    input.extend_from_slice(&len.to_be_bytes());
    for piece in pieces {
        input.extend_from_slice(piece);
    }
    cipher.digest(&input)
}

/// Read the file at `path` (`rel` from the data directory) into how it is
/// kept under `limits`, holding one piece in memory at a time.
///
/// # Errors
/// The I/O error reading it.
pub fn read_stored(
    cipher: &SealCipher,
    path: &Path,
    rel: &str,
    limits: Limits,
) -> std::io::Result<Stored> {
    let mut file = File::open(path)?;
    let chunk = limits.chunk;
    let mut piece = read_up_to(&mut file, chunk)?;
    if (piece.len() as u64) <= limits.inline_max && piece.len() < chunk as usize {
        return Ok(Stored::Inline(piece));
    }
    let (mut len, mut pieces) = (0_u64, Vec::new());
    while !piece.is_empty() {
        len += piece.len() as u64;
        pieces.push(cipher.digest(&piece));
        if piece.len() < chunk as usize {
            break;
        }
        piece = read_up_to(&mut file, chunk)?;
    }
    let hash = blob_hash(cipher, len, &pieces);
    if len > limits.file_max {
        return Ok(Stored::File {
            hash,
            len,
            path: rel.to_string(),
        });
    }
    Ok(Stored::Blob(BlobRef {
        hash,
        len,
        chunk,
        pieces,
    }))
}

/// Piece `index` of a file read in pieces of `chunk` bytes.
///
/// # Errors
/// The I/O error reading it.
pub fn read_piece(path: &Path, chunk: u32, index: usize) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let at = u64::from(chunk).saturating_mul(index as u64);
    file.seek(SeekFrom::Start(at))?;
    read_up_to(&mut file, chunk)
}

/// Up to `max` bytes from `file`: fewer only at its end.
fn read_up_to(file: &mut File, max: u32) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    file.take(u64::from(max)).read_to_end(&mut out)?;
    Ok(out)
}
