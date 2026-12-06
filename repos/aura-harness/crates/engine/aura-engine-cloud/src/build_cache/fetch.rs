//! The command a machine runs to fetch a cached build from the runner
//! and check it, and what its output means.
//!
//! ## Invariants
//!
//! - The bearer goes to curl on stdin (`-H @-`): it is never in the
//!   command line, the process list or a file on the machine.
//! - The binary is left at the staged path only when its sha256 is the
//!   one the hub computed from its own bytes; every failure removes it.
//! - Every step has a limit: connect in 3 s, all in 60 s, and slower
//!   than 1 MB/s for 10 s is a failure.

use std::fmt;

use super::{is_build_id, is_sha256};

/// Where the fetched build is unpacked: where the install steps find a
/// staged build (`fleet::update::STAGED_BINARY`).
pub const FETCHED_BINARY: &str = "/tmp/aura.update";
/// Where it is downloaded first.
const FETCHED_PACKED: &str = "/tmp/aura.fetch.gz";
/// Exit code when the download failed; stdout then says the HTTP code.
const EXIT_DOWNLOAD: i32 = 3;
/// Exit code when it didn't unpack.
const EXIT_UNPACK: i32 = 4;
/// Exit code when its sha256 isn't the hub's.
const EXIT_HASH: i32 = 5;

/// The path a machine fetches build `build` from on the runner's node.
#[must_use]
pub fn packed_route(build: &str) -> String {
    format!("/v1/builds/{build}/packed")
}

/// The fetch command for build `build` from the runner at `base_url`,
/// checked against `sha256`; `None` when any of them isn't safe to put
/// in a shell command.
#[must_use]
pub fn fetch_script(base_url: &str, build: &str, sha256: &str) -> Option<String> {
    script_at(base_url, build, sha256, (FETCHED_BINARY, FETCHED_PACKED))
}

/// [`fetch_script`], unpacking at `binary` after a download to `packed`.
fn script_at(
    base_url: &str,
    build: &str,
    sha256: &str,
    (binary, packed): (&str, &str),
) -> Option<String> {
    let url_is_safe = base_url.starts_with("https://")
        && base_url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:/".contains(&b));
    if !url_is_safe || !is_build_id(build) || !is_sha256(sha256) {
        return None;
    }
    let url = format!("{}{}", base_url.trim_end_matches('/'), packed_route(build));
    Some(format!(
        "set -u; rm -f '{binary}' '{packed}'; \
code=$(curl -sS -f -H @- --connect-timeout 3 --max-time 60 \
--speed-limit 1000000 --speed-time 10 -o '{packed}' -w '%{{http_code}}' '{url}') \
|| {{ echo http $code; rm -f '{packed}'; exit {EXIT_DOWNLOAD}; }}; \
gzip -dc '{packed}' > '{binary}' \
|| {{ rm -f '{binary}' '{packed}'; exit {EXIT_UNPACK}; }}; \
rm -f '{packed}'; \
echo '{sha256}  {binary}' | sha256sum -c --status \
|| {{ rm -f '{binary}'; exit {EXIT_HASH}; }}"
    ))
}

/// What the fetch command is given on stdin: the bearer, as a header.
#[must_use]
pub fn fetch_stdin(capability: &str) -> Vec<u8> {
    format!("Authorization: Bearer {capability}\n").into_bytes()
}

/// Why a machine got no cached build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchMiss {
    /// The runner doesn't have it (404), or it was refused
    NotCached(String),
    /// The download failed for another reason
    Download(String),
    /// It didn't unpack
    Unpack,
    /// Its sha256 isn't the hub's
    HashMismatch,
    /// The command failed otherwise
    Failed(i32, String),
}

impl fmt::Display for FetchMiss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotCached(why) => write!(f, "no cached build ({why})"),
            Self::Download(why) => write!(f, "fetch failed: {why}"),
            Self::Unpack => write!(f, "fetch failed: the build didn't unpack"),
            Self::HashMismatch => write!(f, "hash mismatch"),
            Self::Failed(code, why) => write!(f, "fetch failed: exit {code}: {why}"),
        }
    }
}

/// What a fetch command that ended with `exit_code`, printing `stdout`
/// and `stderr`, did.
///
/// # Errors
/// The [`FetchMiss`] when it left no checked build.
pub fn outcome(exit_code: i32, stdout: &str, stderr: &str) -> Result<(), FetchMiss> {
    let why = || {
        let text = format!("{} {}", stdout.trim(), stderr.trim());
        text.trim().chars().take(200).collect::<String>()
    };
    match exit_code {
        0 => Ok(()),
        EXIT_DOWNLOAD => {
            let code = stdout
                .split_whitespace()
                .skip_while(|word| *word != "http")
                .nth(1)
                .unwrap_or("000");
            match code {
                "404" | "401" | "403" => Err(FetchMiss::NotCached(format!("HTTP {code}"))),
                _ => Err(FetchMiss::Download(why())),
            }
        }
        EXIT_UNPACK => Err(FetchMiss::Unpack),
        EXIT_HASH => Err(FetchMiss::HashMismatch),
        other => Err(FetchMiss::Failed(other, why())),
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
