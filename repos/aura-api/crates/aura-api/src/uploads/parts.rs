//! Files that span requests. Each part is a separate private Blob object;
//! the client writes the manifest last and verifies its digest on reassembly.
//! Part and manifest requests are bounded, not the total file size.

use super::{owner, FileName, UploadError, UploadId, VERCEL_FILE_LIMIT};
use crate::auth::ZosUserId;
use serde::{Deserialize, Serialize};

/// Size of every part except the last, small enough for one Vercel request.
pub const PART_BYTES: usize = VERCEL_FILE_LIMIT;
/// Maximum size of a manifest request or read from Blob, in bytes.
pub const MANIFEST_LIMIT: usize = 4096;

/// The client's description of the file after all parts have been sent.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewUpload {
    /// Size of the whole file, in bytes.
    pub bytes: u64,
    /// SHA-256 of the whole file, as lowercase hex.
    pub sha256: String,
}

/// The stored `manifest.json`, including the derived layout of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Size of the whole file, in bytes.
    pub bytes: u64,
    /// SHA-256 of the whole file, as lowercase hex.
    pub sha256: String,
    /// Size of every part except the last.
    pub part_bytes: u64,
    /// Number of parts needed for `bytes`.
    pub parts: u64,
}

impl Manifest {
    /// Derive the layout from the declared byte count, without reading parts.
    ///
    /// # Errors
    /// [`UploadError::BadManifest`] for an empty file or a malformed digest.
    pub fn new(upload: NewUpload) -> Result<Self, UploadError> {
        if upload.bytes == 0 {
            return Err(UploadError::BadManifest("must have bytes"));
        }
        if upload.sha256.len() != 64
            || !upload
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(UploadError::BadManifest(
                "sha256 must be 64 lowercase hex digits",
            ));
        }
        let part_bytes = PART_BYTES as u64;
        Ok(Self {
            bytes: upload.bytes,
            sha256: upload.sha256,
            part_bytes,
            parts: upload.bytes.div_ceil(part_bytes),
        })
    }
}

/// Parse a canonical zero-based part index. The digit limit bounds the path
/// segment only; it does not constrain the manifest's declared size.
///
/// # Errors
/// [`UploadError::BadPart`] unless `raw` is one to nine ASCII decimal digits
/// with no leading zero except `0` itself.
pub fn part_number(raw: &str) -> Result<u64, UploadError> {
    if !(1..=9).contains(&raw.len())
        || (raw.len() > 1 && raw.starts_with('0'))
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(UploadError::BadPart);
    }
    raw.parse().map_err(|_| UploadError::BadPart)
}

fn root(user: &ZosUserId, id: &UploadId, name: &FileName) -> String {
    format!("upload-parts/{}/{id}/{}", owner(user), name.as_str())
}

/// The Blob pathname for a numbered part of this user's file.
#[must_use]
pub fn part_key(user: &ZosUserId, id: &UploadId, name: &FileName, part: u64) -> String {
    format!("{}/{part}", root(user, id, name))
}

/// The Blob pathname for this user's completion manifest.
#[must_use]
pub fn manifest_key(user: &ZosUserId, id: &UploadId, name: &FileName) -> String {
    format!("{}/manifest.json", root(user, id, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_numbers_have_one_canonical_spelling() {
        for (raw, number) in [("0", 0), ("64", 64), ("999999999", 999_999_999)] {
            assert_eq!(part_number(raw), Ok(number));
        }
        for raw in ["", "00", "01", "1000000000", "-1", "+2", "1 ", "١", "1/2"] {
            assert_eq!(part_number(raw), Err(UploadError::BadPart), "{raw}");
        }
    }

    #[test]
    fn manifest_rounds_up_without_a_total_size_limit() {
        let size = PART_BYTES as u64;
        let hash = "0123456789abcdef".repeat(4);
        for (bytes, parts) in [(1, 1), (size, 1), (size + 1, 2), (u64::MAX, 1_u64 << 42)] {
            let manifest = Manifest::new(NewUpload {
                bytes,
                sha256: hash.clone(),
            })
            .unwrap();
            let wire = serde_json::to_value(&manifest).unwrap();
            assert_eq!(
                wire,
                serde_json::json!({
                    "bytes": bytes, "sha256": hash, "part_bytes": 4_194_304, "parts": parts
                })
            );
            assert_eq!(serde_json::from_value::<Manifest>(wire).unwrap(), manifest);
        }
    }

    #[test]
    fn manifest_rejects_empty_files_bad_digests_and_extra_fields() {
        let hash = "a".repeat(64);
        let extra = serde_json::json!({"bytes": 1, "sha256": hash, "parts": 1});
        assert!(serde_json::from_value::<NewUpload>(extra).is_err());
        for (bytes, sha256) in [
            (0, hash),
            (1, "a".repeat(63)),
            (1, "A".repeat(64)),
            (1, "g".repeat(64)),
        ] {
            assert!(matches!(
                Manifest::new(NewUpload { bytes, sha256 }),
                Err(UploadError::BadManifest(_))
            ));
        }
    }

    #[test]
    fn part_and_manifest_keys_are_scoped_to_owner_id_and_name() {
        let id = UploadId::parse("ab-1").unwrap();
        let name = FileName::parse("large file.bin").unwrap();
        let user = ZosUserId::new("zos-user-1").unwrap();
        let other = ZosUserId::new("zos-user-2").unwrap();
        let root = format!("upload-parts/{}/ab-1/large file.bin", owner(&user));
        assert_eq!(part_key(&user, &id, &name, 64), format!("{root}/64"));
        assert_eq!(
            manifest_key(&user, &id, &name),
            format!("{root}/manifest.json")
        );
        assert_ne!(
            manifest_key(&other, &id, &name),
            manifest_key(&user, &id, &name)
        );
    }
}
