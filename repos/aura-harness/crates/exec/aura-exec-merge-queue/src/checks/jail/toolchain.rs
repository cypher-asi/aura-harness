//! The toolchains a jailed check needs, read by the node from the tree's
//! `rust-toolchain.toml` (or `rust-toolchain`) files before the prepare
//! step, so that step installs them, with the network it has, and the
//! check, which has none, finds them.
//!
//! ## Invariants
//!
//! - Only plain names (`1.100.1`, `stable`, `nightly-2026-01-01`,
//!   `clippy`, `wasm32-unknown-unknown`) pass, so nothing of a file
//!   reaches the prepare step's shell but a word.
//! - A file naming a custom toolchain `path` is refused: rustup would run
//!   a compiler from the tree in the prepare step, which has network.

use serde::Deserialize;

/// Most bytes of a toolchain file read.
pub(super) const MAX_FILE: u64 = 64 * 1024;
/// The names rustup reads a toolchain from.
pub(super) const FILES: [&str; 2] = ["rust-toolchain.toml", "rust-toolchain"];

/// A toolchain to install before a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolchain {
    /// Its channel
    pub channel: String,
    /// Its components besides the minimal profile's
    pub components: Vec<String>,
    /// The targets it builds for besides the host's
    pub targets: Vec<String>,
}

impl Toolchain {
    /// How the prepare step reads it: `channel:component,...:target,...`.
    #[must_use]
    pub fn spec(&self) -> String {
        format!(
            "{}:{}:{}",
            self.channel,
            self.components.join(","),
            self.targets.join(",")
        )
    }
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
    #[serde(default)]
    targets: Vec<String>,
}

/// The toolchain in a toolchain file's `bytes`.
///
/// # Errors
/// It isn't UTF-8 or doesn't parse, names a `path` or no channel, or
/// names something that isn't a plain name.
pub fn parse(bytes: &[u8]) -> Result<Toolchain, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "it isn't UTF-8".to_string())?;
    let trimmed = text.trim();
    if !trimmed.contains('[') {
        // The legacy file: the channel alone.
        return checked(Toolchain {
            channel: trimmed.to_string(),
            components: Vec::new(),
            targets: Vec::new(),
        });
    }
    let file: File = toml::from_str(text).map_err(|e| format!("it doesn't parse: {e}"))?;
    if file.toolchain.path.is_some() {
        return Err("a custom toolchain path isn't installed".to_string());
    }
    let channel = file
        .toolchain
        .channel
        .ok_or_else(|| "it names no channel".to_string())?;
    checked(Toolchain {
        channel,
        components: file.toolchain.components,
        targets: file.toolchain.targets,
    })
}

/// Whether `path` (relative to the tree's top, `/`-separated) is a
/// toolchain file the jail reads: at the top or at most two folders down,
/// where a project of the monorepo keeps one.
#[must_use]
pub fn is_toolchain_file(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    FILES.contains(&name) && parts.count() <= 2
}

fn checked(toolchain: Toolchain) -> Result<Toolchain, String> {
    let names = std::iter::once(&toolchain.channel)
        .chain(&toolchain.components)
        .chain(&toolchain.targets);
    for name in names {
        if !is_plain(name) {
            return Err(format!("{name:?} isn't a plain toolchain name"));
        }
    }
    Ok(toolchain)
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
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn a_pinned_toolchain_its_components_and_targets_are_read() {
        let file = b"[toolchain]\nchannel = \"1.100.1\"\ncomponents = [\"rustfmt\", \"clippy\"]\ntargets = [\"wasm32-unknown-unknown\"]\nprofile = \"minimal\"\n";
        let toolchain = parse(file).expect("reads");
        assert_eq!(toolchain.channel, "1.100.1");
        assert_eq!(toolchain.components, ["rustfmt", "clippy"]);
        assert_eq!(toolchain.targets, ["wasm32-unknown-unknown"]);
        assert_eq!(
            toolchain.spec(),
            "1.100.1:rustfmt,clippy:wasm32-unknown-unknown"
        );
    }

    #[test]
    fn a_legacy_file_is_its_channel() {
        let toolchain = parse(b"stable\n").expect("reads");
        assert_eq!(toolchain.spec(), "stable::");
    }

    #[test]
    fn paths_and_words_that_are_not_names_are_refused() {
        for file in [
            "[toolchain]\npath = \"/tmp/evil\"\n",
            "[toolchain]\nchannel = \"1.0; rm -rf /\"\n",
            "[toolchain]\nchannel = \"stable\"\ncomponents = [\"$(id)\"]\n",
            "[toolchain]\nchannel = \"stable\"\ntargets = [\"-x\"]\n",
            "[toolchain]\nprofile = \"minimal\"\n",
            "a b",
        ] {
            assert!(parse(file.as_bytes()).is_err(), "{file}");
        }
    }

    #[test]
    fn toolchain_files_are_found_at_the_top_and_in_projects() {
        for path in [
            "rust-toolchain.toml",
            "rust-toolchain",
            "repos/aura-harness/rust-toolchain.toml",
        ] {
            assert!(is_toolchain_file(path), "{path}");
        }
        for path in ["a/b/c/rust-toolchain.toml", "rust-toolchain.toml.bak", "x"] {
            assert!(!is_toolchain_file(path), "{path}");
        }
    }
}
