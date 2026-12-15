//! Per-install bearer secret: env override, persisted file, or freshly minted.

use std::path::Path;

/// File name used for persisted per-install auth tokens under `$data_dir`.
const AUTH_TOKEN_FILENAME: &str = "auth_token";

/// Resolve the bearer secret the node will enforce on protected routes.
///
/// Source order, matching the Wave 5 / phase-4 security hardening spec:
///
/// 1. `AURA_NODE_AUTH_TOKEN` environment variable — if present and
///    non-empty, used verbatim. Not persisted and not printed; the
///    operator is assumed to have deliberately set it.
/// 2. `$data_dir/auth_token` file — if present and non-empty, reused
///    so operators don't get a fresh token on every restart. On Unix
///    the file's mode must be `0600`; anything more permissive is
///    treated as tampered and a fresh token is minted over the top.
/// 3. Otherwise a new 32-byte random value is minted (hex-encoded to
///    64 chars), written to `$data_dir/auth_token` with mode `0600`
///    on Unix, and printed **once** to stderr so the launching shell
///    can copy it into client tooling.
///
/// Steps 2 and 3 run only when `loopback` (the node listens on loopback
/// alone). Off loopback the token must come from the environment: a
/// minted token printed to a hosted node's logs, or a file left in its
/// data directory, is readable by more than the operator. A cloud node
/// takes its hub's claim tokens instead and never calls this.
///
/// # Errors
///
/// `PermissionDenied` off loopback without `AURA_NODE_AUTH_TOKEN`, so
/// `Node::run` refuses to start; otherwise the token file's I/O errors.
pub fn resolve_auth_token(data_dir: &Path, loopback: bool) -> std::io::Result<String> {
    let env = std::env::var("AURA_NODE_AUTH_TOKEN").ok();
    resolve_from(env.as_deref(), data_dir, loopback)
}

fn resolve_from(env: Option<&str>, data_dir: &Path, loopback: bool) -> std::io::Result<String> {
    if let Some(trimmed) = env.map(str::trim).filter(|t| !t.is_empty()) {
        return Ok(trimmed.to_string());
    }
    if !loopback {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "AURA_NODE_AUTH_TOKEN must be set when the node listens beyond loopback",
        ));
    }

    let token_path = data_dir.join(AUTH_TOKEN_FILENAME);
    if let Some(existing) = read_existing_auth_token(&token_path) {
        return Ok(existing);
    }

    let token = mint_auth_token();
    std::fs::create_dir_all(data_dir)?;
    write_auth_token(&token_path, &token)?;
    // Log-once to stderr matches the `jupyter notebook` UX: a human
    // can copy the token into curl/browser tooling on first launch.
    // Do NOT promote this to stdout, the tracing logger, or any file
    // other than `$data_dir/auth_token` — the token is only as strong
    // as its handling.
    eprintln!(
        "aura-node auth token: {token} (store in client: export AURA_NODE_AUTH_TOKEN={token})"
    );
    Ok(token)
}

/// Try to reuse an on-disk auth token.
///
/// Returns `None` when the file is missing, empty, unreadable, or —
/// on Unix — has permissions more permissive than `0600`. In each of
/// those cases the caller mints a fresh token instead so an attacker
/// who managed to drop a world-readable file can't pin the secret.
fn read_existing_auth_token(path: &Path) -> Option<String> {
    let contents = std::fs::read_to_string(path).ok()?;
    let trimmed = contents.trim();
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path).ok()?;
        // Reject any group / world bits — `0o077` tests "other than
        // owner-rw"; anything matching is considered tampered.
        if meta.permissions().mode() & 0o077 != 0 {
            return None;
        }
    }
    Some(trimmed.to_string())
}

/// Mint a 32-byte random hex token (~256 bits of entropy).
///
/// Uses two `uuid::Uuid::new_v4()` values concatenated so we don't have
/// to pull in `rand` just for this — `uuid` is already a workspace
/// dependency and v4 UUIDs are cryptographically random on every
/// supported platform. Mirrors the pattern used by the terminal-mode
/// `api_server` minted in phase 3.
fn mint_auth_token() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{a}{b}")
}

/// Persist `token` at `path` with tight permissions.
///
/// On Unix the file is created with mode `0600` via `OpenOptions::mode`
/// so we never briefly expose a world-readable file. On Windows we fall
/// back to a plain write; NTFS ACLs are inherited from the parent data
/// directory and the token file never contains anything a Windows user
/// wouldn't already have access to (everything runs under their own
/// account).
fn write_auth_token(path: &Path, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(token.as_bytes())?;
        f.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        f.write_all(token.as_bytes())?;
        f.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_loopback_without_env_refuses_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_from(None, dir.path(), false).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(!dir.path().join(AUTH_TOKEN_FILENAME).exists());

        let err = resolve_from(Some("   "), dir.path(), false).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn off_loopback_ignores_a_persisted_token() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AUTH_TOKEN_FILENAME);
        write_auth_token(&path, "persisted-token").unwrap();
        assert!(resolve_from(None, dir.path(), false).is_err());
    }

    #[test]
    fn env_token_wins_everywhere() {
        let dir = tempfile::tempdir().unwrap();
        for loopback in [true, false] {
            let token = resolve_from(Some(" from-env "), dir.path(), loopback).unwrap();
            assert_eq!(token, "from-env");
        }
        assert!(!dir.path().join(AUTH_TOKEN_FILENAME).exists());
    }

    #[test]
    fn loopback_mints_once_then_reuses_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let minted = resolve_from(None, dir.path(), true).unwrap();
        assert_eq!(minted.len(), 64);
        assert_eq!(resolve_from(None, dir.path(), true).unwrap(), minted);
    }
}
