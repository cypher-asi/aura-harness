//! Which build of aura this node runs: the blake3 digest of its own
//! executable, as the hub computes it for the cloud build it uploads
//! (`aura_engine_cloud::snapshots::binary_digest`: hex, first 16). The
//! node reports it at claim (`NodeClaimed::build`), so the hub can tell a
//! machine still on an older aura and update it before its agents get
//! commit and ship tools.
//!
//! Read once, off the request path: [`warm`] starts it on a thread of its
//! own when the node starts; [`own`] waits for that (or reads it itself)
//! the first time it is asked.

use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

static OWN: OnceLock<Option<String>> = OnceLock::new();

/// Start reading this node's digest on a thread of its own.
pub(crate) fn warm() {
    let started = std::thread::Builder::new()
        .name("aura-build-digest".into())
        .spawn(|| {
            own();
        });
    if let Err(error) = started {
        tracing::debug!(%error, "Could not read the build digest ahead of the claim");
    }
}

/// This node's build digest; `None` when its executable can't be read.
pub(crate) fn own() -> Option<String> {
    OWN.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        match digest(&exe) {
            Ok(digest) => Some(digest),
            Err(error) => {
                tracing::warn!(path = %exe.display(), %error, "Could not read this node's executable");
                None
            }
        }
    })
    .clone()
}

/// This node's build digest when it was already read; never reads the
/// executable itself, so a request can ask (`/health`).
pub(crate) fn cached() -> Option<String> {
    OWN.get().cloned().flatten()
}

/// The digest of the file at `path`: blake3, hex, its first 16 characters.
pub(crate) fn digest(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(buffer.get(..read).unwrap_or_default());
    }
    Ok(hasher.finalize().to_hex().chars().take(16).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_digest_is_blake3_hex_cut_to_16_as_the_hub_computes_it() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("aura");
        std::fs::write(&path, b"a cloud build").unwrap_or_else(|e| panic!("{e}"));
        let expected: String = blake3::hash(b"a cloud build")
            .to_hex()
            .chars()
            .take(16)
            .collect();
        assert_eq!(super::digest(&path).ok(), Some(expected));
        assert!(
            super::own().is_some_and(|own| own.len() == 16),
            "the test binary reads"
        );
    }
}
