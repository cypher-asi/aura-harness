//! Blobs: a domain's large values, content-addressed and deduped in
//! `aura_db`'s `blobs`, in chunks of up to 8 MB, each compressed with zstd
//! and then sealed (`docs/postgres-migration.md`, section 2.4, D8).
//!
//! A domain whose rows keep large values out of line gives a
//! [`BlobSource`] ([`Domain::blobs`]): for each local row, the blob its
//! body names, with the file it reads from. Each pass of the domain then
//!
//! 1. sends the chunks Postgres doesn't have, each in a transaction of its
//!    own, before the rows: an interrupted copy keeps what it sent and
//!    resumes with only what is missing, and a value is one blob however
//!    many rows name it;
//! 2. sends the rows, as for every domain;
//! 3. deletes this writer's blobs of the domain's tables that no local row
//!    names any more.
//!
//! # Invariants
//!
//! - A chunk is read again from its file when sent, and sent only if it
//!   is still the piece the listing hashed: a file rewritten since waits
//!   for the next pass, which lists it again. Nothing is ever sent wrong.
//! - Nothing here writes locally.
//! - At most one chunk is in memory at a time, and opening one never
//!   inflates it past [`MAX_CHUNK`].

mod send;
mod verify;

use crate::domains::sync::Digested;
#[cfg(doc)]
use crate::domains::Domain;
use aura_db::Table;
use aura_store_db::SealCipher;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Most bytes in one chunk, before it is compressed
/// (`docs/postgres-migration.md`, section 2.4).
pub const MAX_CHUNK: u32 = 8 * 1024 * 1024;

/// A local blob: what its row's body names, and where to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBlob {
    /// Keyed hash of the whole value
    pub hash: [u8; 32],
    pub len: u64,
    /// Bytes of each piece but the last
    pub chunk: u32,
    /// Each piece's keyed digest, in order
    pub pieces: Vec<[u8; 32]>,
    /// The file it is read from
    pub path: PathBuf,
}

/// Where a domain's rows keep their large values.
pub trait BlobSource: Send + Sync {
    /// The blob the row `key` of `table`, whose plain body is `plain`,
    /// keeps its value in, if any.
    fn blob_of(&self, table: Table, key: &[u8], plain: &[u8]) -> Option<LocalBlob>;
}

/// The blobs `local`'s rows name, by table and hash: one per value.
fn referenced(
    source: &dyn BlobSource,
    local: &BTreeMap<Table, Vec<Digested>>,
) -> BTreeMap<Table, BTreeMap<[u8; 32], LocalBlob>> {
    let mut blobs: BTreeMap<Table, BTreeMap<[u8; 32], LocalBlob>> = BTreeMap::new();
    for (&table, rows) in local {
        for row in rows {
            if let Some(blob) = source.blob_of(table, &row.key, &row.plain) {
                blobs
                    .entry(table)
                    .or_default()
                    .entry(blob.hash)
                    .or_insert(blob);
            }
        }
    }
    blobs
}

/// A copied chunk's plain bytes: opened, then inflated, if it is either.
fn open_chunk(cipher: &SealCipher, body: &[u8]) -> Option<Vec<u8>> {
    let packed = cipher.open(body).ok()?;
    zstd::bulk::decompress(&packed, MAX_CHUNK as usize).ok()
}

/// Whether a copied chunk opens to bytes whose digest is `digest`, worked
/// out on the blocking pool.
async fn opens_to(cipher: &Arc<SealCipher>, body: Vec<u8>, digest: [u8; 32]) -> bool {
    let cipher = Arc::clone(cipher);
    tokio::task::spawn_blocking(move || {
        open_chunk(&cipher, &body).is_some_and(|plain| cipher.digest(&plain) == digest)
    })
    .await
    .unwrap_or(false)
}

/// The chunk's name in verify's report: `blobs/<hash in hex>:<index>`.
fn chunk_name(hash: &[u8], chunk: u32) -> String {
    use std::fmt::Write as _;
    let mut name = String::from("blobs/");
    for byte in hash {
        let _ = write!(name, "{byte:02x}");
    }
    let _ = write!(name, ":{chunk}");
    name
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher() -> SealCipher {
        SealCipher::new(&[7; 32])
    }

    #[test]
    fn a_chunk_opens_only_when_sealed_and_packed_by_this_key() {
        let plain = b"a piece of a session".repeat(100);
        let packed = zstd::bulk::compress(&plain, 3).unwrap();
        let body = cipher().seal(&packed).unwrap();
        assert_eq!(open_chunk(&cipher(), &body).unwrap(), plain);
        assert_eq!(open_chunk(&SealCipher::new(&[8; 32]), &body), None);
        assert_eq!(
            open_chunk(&cipher(), &cipher().seal(b"not zstd").unwrap()),
            None
        );
    }

    #[test]
    fn a_chunk_is_named_by_its_hash_and_index() {
        assert_eq!(chunk_name(&[0xab, 0x01], 3), "blobs/ab01:3");
    }
}
