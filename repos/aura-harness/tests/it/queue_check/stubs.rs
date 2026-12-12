//! The stub tools a case runs the script with, in `.stub-bin` at the top
//! of its repo, first on `PATH`: `stub_cargo.sh` (mod.rs says how it
//! answers) and `stub_rustup.sh`. The stub `rustup` has the wasm32 target
//! installed, and has it missing under `QUEUE_CHECK_NO_WASM`: then its
//! `rustup target add` is recorded and works, or fails when the variable
//! is `unaddable`. Neither stub ever touches this machine's toolchain.

use std::fs;
use std::path::{Path, PathBuf};

const STUB_CARGO: &str = include_str!("stub_cargo.sh");
const STUB_RUSTUP: &str = include_str!("stub_rustup.sh");

/// Run under the queue, these tests inherit its variables: the case
/// decides them, so each is cleared first.
pub(super) const INHERITED: [&str; 26] = [
    "AURA_QUEUE_BASE",
    // What the queue's jail sets (aura_exec_merge_queue::jail).
    "AURA_QUEUE_OFFLINE",
    "AURA_QUEUE_INSTALL",
    "AURA_QUEUE_CONTAINER",
    "AURA_QUEUE_SELECT",
    "AURA_QUEUE_BATCH",
    "AURA_QUEUE_NEXTEST",
    "AURA_QUEUE_FMT",
    "AURA_QUEUE_TESTS",
    "AURA_QUEUE_TIP",
    "QUEUE_CHECK_STUB_NEXTEST",
    "QUEUE_CHECK_NO_RUSTFMT",
    "QUEUE_CHECK_REAL_FMT",
    "AURA_QUEUE_CLIPPY",
    "QUEUE_CHECK_NO_CLIPPY",
    "QUEUE_CHECK_CLIPPY_WARNS",
    "QUEUE_CHECK_RECORD_CLIPPY",
    "AURA_QUEUE_POLICY",
    "QUEUE_CHECK_RECORD_POLICY",
    "QUEUE_CHECK_POLICY_FAILS",
    "QUEUE_CHECK_NO_POLICY_TOOL",
    "QUEUE_CHECK_FAIL_ONCE",
    "QUEUE_CHECK_NO_WASM",
    "CARGO_DB_URLS",
    "AURA_DB_TEST_URL",
    "DATABASE_URL",
];

/// Write the stub `cargo` and `rustup` into `root/.stub-bin`; that folder.
pub(super) fn install(root: &Path) -> PathBuf {
    let bin = root.join(".stub-bin");
    fs::create_dir_all(&bin).unwrap();
    for (name, text) in [("cargo", STUB_CARGO), ("rustup", STUB_RUSTUP)] {
        let tool = bin.join(name);
        fs::write(&tool, text).unwrap();
        make_executable(&tool);
    }
    bin
}

#[cfg(unix)]
pub(crate) fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(not(unix))]
pub(crate) fn make_executable(_: &Path) {}
