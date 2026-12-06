//! The fetch command, run by a real shell against a stand-in `curl`: it
//! leaves the build only when its hash is right, and says why it didn't.

use std::path::Path;
use std::process::{Command, Stdio};

use super::*;
use crate::build_cache::sha256_hex;
use crate::build_cache::store::pack;

const BUILD_ID: &str = "0123456789abcdef";

/// Stands in for curl: keeps its stdin, and serves as `STUB_MODE` says.
const STUB_CURL: &str = r#"#!/bin/sh
cat > "$STUB_DIR/stdin"
out=""
while [ $# -gt 0 ]; do
  case "$1" in -o) out="$2"; shift ;; esac
  shift
done
case "$STUB_MODE" in
  ok) cp "$STUB_DIR/served.gz" "$out"; printf 200 ;;
  missing) printf 404; exit 22 ;;
  garbage) printf 'not gzip' > "$out"; printf 200 ;;
esac
"#;

/// Run the fetch of a build served as `mode`, checked against `sha256`,
/// in `dir`; its exit code and stdout.
fn run(dir: &Path, mode: &str, sha256: &str) -> (i32, String) {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap_or_else(|e| panic!("{e}"));
    let curl = bin.join("curl");
    std::fs::write(&curl, STUB_CURL).unwrap_or_else(|e| panic!("{e}"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let staged = dir.join("aura.update").display().to_string();
    let packed = dir.join("aura.fetch.gz").display().to_string();
    let script = script_at(
        "https://runner.boxd.sh",
        BUILD_ID,
        sha256,
        (&staged, &packed),
    )
    .unwrap_or_else(|| panic!("a safe script"));
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut child = Command::new("bash")
        .args(["-c", &script])
        .env("PATH", path)
        .env("STUB_DIR", dir)
        .env("STUB_MODE", mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write as _;
        stdin
            .write_all(&fetch_stdin("bearer-123"))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let out = child.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
    )
}

/// A folder serving `binary` packed.
fn serving(binary: &[u8]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let packed = pack(binary).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(dir.path().join("served.gz"), packed).unwrap_or_else(|e| panic!("{e}"));
    dir
}

#[test]
fn a_fetched_build_with_the_hubs_hash_is_staged() {
    let dir = serving(b"the hub's aura");
    let (code, stdout) = run(dir.path(), "ok", &sha256_hex(b"the hub's aura"));
    assert_eq!(outcome(code, &stdout, ""), Ok(()));
    assert_eq!(
        std::fs::read(dir.path().join("aura.update"))
            .ok()
            .as_deref(),
        Some(&b"the hub's aura"[..])
    );
    assert!(!dir.path().join("aura.fetch.gz").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("stdin"))
            .ok()
            .as_deref(),
        Some("Authorization: Bearer bearer-123\n"),
        "the bearer came on stdin"
    );
}

#[test]
fn a_fetched_build_with_another_hash_is_removed() {
    let dir = serving(b"another aura");
    let (code, stdout) = run(dir.path(), "ok", &sha256_hex(b"the hub's aura"));
    assert_eq!(outcome(code, &stdout, ""), Err(FetchMiss::HashMismatch));
    assert!(!dir.path().join("aura.update").exists());
}

#[test]
fn a_build_the_runner_lacks_is_a_miss_that_leaves_nothing() {
    let dir = serving(b"the hub's aura");
    let (code, stdout) = run(dir.path(), "missing", &sha256_hex(b"the hub's aura"));
    assert_eq!(
        outcome(code, &stdout, ""),
        Err(FetchMiss::NotCached("HTTP 404".into()))
    );
    assert!(!dir.path().join("aura.update").exists());
    assert!(!dir.path().join("aura.fetch.gz").exists());
}

#[test]
fn a_download_that_does_not_unpack_leaves_nothing() {
    let dir = serving(b"the hub's aura");
    let (code, stdout) = run(dir.path(), "garbage", &sha256_hex(b"the hub's aura"));
    assert_eq!(outcome(code, &stdout, ""), Err(FetchMiss::Unpack));
    assert!(!dir.path().join("aura.update").exists());
}
