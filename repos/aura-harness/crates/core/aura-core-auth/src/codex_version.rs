//! Which Codex release ChatGPT plan calls identify as.
//!
//! The Codex backend lists only the models whose minimum Codex release is
//! at or below the release a client names (`GET /models?client_version=`),
//! so an older release hides the newest models even when the plan offers
//! them. [`CODEX_CLIENT_VERSION`] is the release this build was checked
//! against; [`CODEX_CLIENT_VERSION_ENV`] names a newer one without a
//! rebuild, for a model Codex gates on a release newer than this build's.
//!
//! Invariant: the release used is never older than
//! [`CODEX_CLIENT_VERSION`], so a setting left over from an older Aura
//! cannot hide models this build knows.

use std::sync::OnceLock;

/// Codex release this build identifies as: the latest when it was last
/// checked, and the first to list GPT-6.3 Astra (it needs 0.177.0).
pub const CODEX_CLIENT_VERSION: &str = "0.177.4";

/// Env var naming a newer Codex release (`major.minor.patch`) for ChatGPT
/// plan calls to identify as. Ignored when malformed or not newer than
/// [`CODEX_CLIENT_VERSION`].
pub const CODEX_CLIENT_VERSION_ENV: &str = "AURA_CODEX_CLIENT_VERSION";

/// The Codex release ChatGPT plan calls identify as: the newer of
/// [`CODEX_CLIENT_VERSION`] and [`CODEX_CLIENT_VERSION_ENV`], read once
/// per process.
#[must_use]
pub fn codex_client_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let requested = std::env::var(CODEX_CLIENT_VERSION_ENV).ok();
        effective_codex_version(requested.as_deref()).to_owned()
    })
}

/// `requested` when it is a well-formed release newer than
/// [`CODEX_CLIENT_VERSION`], else [`CODEX_CLIENT_VERSION`].
fn effective_codex_version(requested: Option<&str>) -> &str {
    let built_in = release_numbers(CODEX_CLIENT_VERSION);
    match requested.map(str::trim) {
        Some(requested) if release_numbers(requested).is_some_and(|r| Some(r) > built_in) => {
            requested
        }
        _ => CODEX_CLIENT_VERSION,
    }
}

/// The three numbers of a `major.minor.patch` release, `None` for any
/// other shape (a pre-release tag, a missing part, a sign).
fn release_numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_release_is_well_formed() {
        assert!(release_numbers(CODEX_CLIENT_VERSION).is_some());
    }

    #[test]
    fn a_newer_release_set_in_the_env_is_used() {
        for requested in ["0.177.5", "0.180.0", "1.0.0", " 0.178.0 "] {
            assert_eq!(
                effective_codex_version(Some(requested)),
                requested.trim(),
                "{requested}"
            );
        }
    }

    #[test]
    fn an_older_equal_or_malformed_release_keeps_the_built_in_one() {
        for requested in [
            None,
            Some(""),
            Some("0.172.0"),
            Some(CODEX_CLIENT_VERSION),
            Some("0.177"),
            Some("0.178.0-alpha.1"),
            Some("0.178.0.1"),
            Some("v0.178.0"),
            Some("+0.178.0"),
            Some("latest"),
        ] {
            assert_eq!(
                effective_codex_version(requested),
                CODEX_CLIENT_VERSION,
                "{requested:?}"
            );
        }
    }

    #[test]
    fn releases_compare_by_number_not_by_text() {
        assert_eq!(effective_codex_version(Some("0.1000.0")), "0.1000.0");
        assert_eq!(
            effective_codex_version(Some("0.99.0")),
            CODEX_CLIENT_VERSION
        );
    }
}
