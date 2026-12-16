//! The toolchain a build needs, read by the node from the tree's
//! `rust-toolchain.toml` (or `rust-toolchain`) before the fetch step
//! (`jail.rs`), so the step installs and pins it without running anything
//! of the tree's.
//!
//! ## Invariants
//!
//! - Only plain names (`1.100.1`, `stable`, `nightly-2026-01-01`,
//!   `clippy`) pass, so nothing of the file reaches a shell but a word.
//! - A file naming a custom toolchain `path` is refused: that would run a
//!   compiler from the tree with network in the fetch step.

use std::path::Path;

use serde::Deserialize;

/// Most bytes of a toolchain file read.
const MAX_FILE: u64 = 64 * 1024;
/// The names rustup looks for, nearest first in each folder.
const FILES: [&str; 2] = ["rust-toolchain.toml", "rust-toolchain"];

/// A toolchain to install before a build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolchain {
    /// Its channel
    pub channel: String,
    /// Its components besides the minimal profile's
    pub components: Vec<String>,
    /// The first 16 hex of the blake3 of the file it came from, kept as
    /// the build's provenance
    pub fingerprint: String,
}

#[derive(Deserialize)]
struct File {
    toolchain: Section,
}

#[derive(Deserialize)]
struct Section {
    channel: Option<String>,
    path: Option<String>,
    #[serde(default)]
    components: Vec<String>,
}

/// The toolchain of folder `dir` of the checkout at `source`: the
/// nearest toolchain file from `dir` up to `source`, as rustup finds it;
/// `None` when there is none. Blocking.
///
/// # Errors
/// The file doesn't read, names a `path`, or names something that isn't
/// a plain name.
pub fn find(source: &Path, dir: &str) -> Result<Option<Toolchain>, String> {
    let mut folder = source.join(dir);
    loop {
        for name in FILES {
            let file = folder.join(name);
            let Ok(meta) = std::fs::symlink_metadata(&file) else {
                continue;
            };
            if !meta.file_type().is_file() || meta.len() > MAX_FILE {
                return Err(format!("{} isn't a toolchain file", file.display()));
            }
            let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            return parse(&bytes)
                .map(Some)
                .map_err(|why| format!("{}: {why}", file.display()));
        }
        if folder == source || !folder.pop() || !folder.starts_with(source) {
            return Ok(None);
        }
    }
}

/// The toolchain in a toolchain file's `bytes`.
///
/// # Errors
/// As [`find`].
pub fn parse(bytes: &[u8]) -> Result<Toolchain, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "it isn't UTF-8".to_string())?;
    let fingerprint = blake3::hash(bytes).to_hex()[..16].to_string();
    let trimmed = text.trim();
    if !trimmed.contains('[') {
        // The legacy file: the channel alone.
        return checked(trimmed.to_string(), Vec::new(), fingerprint);
    }
    let file: File = toml::from_str(text).map_err(|e| format!("it doesn't parse: {e}"))?;
    if file.toolchain.path.is_some() {
        return Err("a custom toolchain path isn't built".to_string());
    }
    let channel = file
        .toolchain
        .channel
        .ok_or_else(|| "it names no channel".to_string())?;
    checked(channel, file.toolchain.components, fingerprint)
}

fn checked(
    channel: String,
    components: Vec<String>,
    fingerprint: String,
) -> Result<Toolchain, String> {
    if let Some(bad) = std::iter::once(&channel)
        .chain(&components)
        .find(|name| !is_plain(name))
    {
        return Err(format!("{bad:?} isn't a plain toolchain name"));
    }
    Ok(Toolchain {
        channel,
        components,
        fingerprint,
    })
}

/// Whether `name` is 1 to 64 of letters, digits, `.`, `_` and `-`,
/// starting with a letter or digit.
fn is_plain(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_toolchain_and_its_components_are_read() {
        let file = b"[toolchain]\nchannel = \"1.100.1\"\ncomponents = [\n  \"rustfmt\",\n  \"clippy\",\n]\nprofile = \"minimal\"\n";
        let toolchain = parse(file).expect("reads");
        assert_eq!(toolchain.channel, "1.100.1");
        assert_eq!(toolchain.components, ["rustfmt", "clippy"]);
        assert_eq!(toolchain.fingerprint.len(), 16);
        assert_eq!(parse(b"stable\n").expect("legacy").channel, "stable");
    }

    #[test]
    fn anything_but_plain_names_is_refused() {
        for file in [
            &b"[toolchain]\npath = \"./tools/evil\"\n"[..],
            b"[toolchain]\nchannel = \"stable; curl evil\"\n",
            b"[toolchain]\nchannel = \"stable\"\ncomponents = [\"$(id)\"]\n",
            b"[toolchain]\ncomponents = [\"clippy\"]\n",
            b"-rf\n",
            b"[toolchain\n",
        ] {
            assert!(parse(file).is_err(), "{}", String::from_utf8_lossy(file));
        }
    }

    #[test]
    fn the_nearest_file_from_the_folder_up_is_found() {
        let top = tempfile::tempdir().expect("tempdir");
        let dir = top.path().join("repos/proj");
        std::fs::create_dir_all(&dir).expect("mkdir");
        assert_eq!(find(top.path(), "repos/proj"), Ok(None));
        std::fs::write(
            top.path().join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"1.1.0\"\n",
        )
        .expect("write");
        let found = find(top.path(), "repos/proj").expect("reads");
        assert_eq!(found.map(|t| t.channel).as_deref(), Some("1.1.0"));
        std::fs::write(dir.join("rust-toolchain"), "nightly\n").expect("write");
        let found = find(top.path(), "repos/proj").expect("reads");
        assert_eq!(found.map(|t| t.channel).as_deref(), Some("nightly"));
    }
}
