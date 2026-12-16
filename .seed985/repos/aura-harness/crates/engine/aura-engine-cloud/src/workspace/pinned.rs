//! Retrieve objects only. Never resolve a moving branch on the machine, install
//! credentials, or persist a remote in the snapshot. An unsuccessful cold
//! fetch must leave an empty destination for the ordinary bundle clone.

use super::object_id;
use crate::github::RepoRef;

/// Returns a shell command whose success guarantees the exact commit is
/// available. Use only the Git access already present on the destination.
pub(crate) fn fetch(origin: &str, commit: &str, cold: bool) -> Option<String> {
    let url = RepoRef::from_remote(origin)?.https_url();
    let commit = object_id(commit).ok()?;
    let get = format!(
        "test \"$(git cat-file -t {commit} 2>/dev/null)\" = commit || {{ \
         GIT_TERMINAL_PROMPT=0 timeout 90 git fetch -q --no-tags --no-recurse-submodules \
         --no-write-fetch-head '{url}' {commit} && \
         test \"$(git cat-file -t {commit})\" = commit; }}"
    );
    Some(if cold {
        format!(
            r#"set -e; mkdir -p "$AURA_WORKSPACE"; cd "$AURA_WORKSPACE"; test ! -e .git; tmp=$(mktemp -d .aura-fetch.XXXXXXXX); trap 'rm -rf "$tmp"' EXIT; (cd "$tmp"; git init -q; {get}); mv "$tmp/.git" .git"#
        )
    } else {
        format!(r#"set -e; cd "$AURA_WORKSPACE"; {get}"#)
    })
}

#[cfg(all(test, unix))]
mod tests;
