//! The stub tools a case runs the script with, in `.stub-bin` at the top
//! of its repo, first on `PATH`: `stub_cargo.sh` (mod.rs says how it
//! answers), `stub_rustup.sh` and `stub_rustc.sh`. The stub `rustup` has
//! the wasm32 target installed, and has it missing under
//! `QUEUE_CHECK_NO_WASM`: then its `rustup target add` is recorded and
//! works, or fails when the variable is `unaddable`. The stub `rustc`'s
//! sysroot has no clippy driver, so the lints run as a pass of their own,
//! unless `QUEUE_CHECK_STUB_DRIVER` is set: then its sysroot is
//! `.stub-sysroot`, whose `bin/clippy-driver` (`stub_clippy_driver.sh`)
//! fails on the script's probe, as clippy denying a warning does, or lets
//! it through when the variable is `lax`. No stub ever touches this
//! machine's toolchain.

use std::fs;
use std::path::{Path, PathBuf};

const STUB_CARGO: &str = include_str!("stub_cargo.sh");
const STUB_RUSTUP: &str = include_str!("stub_rustup.sh");
const STUB_RUSTC: &str = include_str!("stub_rustc.sh");
const STUB_DRIVER: &str = include_str!("stub_clippy_driver.sh");

/// Run under the queue, these tests inherit its variables: the case
/// decides them, so each is cleared first.
pub(super) const INHERITED: [&str; 28] = [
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
    "QUEUE_CHECK_STUB_DRIVER",
    // What the script exports for clippy's driver.
    "CLIPPY_ARGS",
    "CARGO_DB_URLS",
    "AURA_DB_TEST_URL",
    "DATABASE_URL",
];

/// Write the stub `cargo`, `rustup` and `rustc` into `root/.stub-bin`,
/// and the clippy driver into `root/.stub-sysroot/bin`; `.stub-bin`.
pub(super) fn install(root: &Path) -> PathBuf {
    let bin = root.join(".stub-bin");
    let sysroot = root.join(".stub-sysroot/bin");
    let tools = [
        (&bin, "cargo", STUB_CARGO),
        (&bin, "rustup", STUB_RUSTUP),
        (&bin, "rustc", STUB_RUSTC),
        (&sysroot, "clippy-driver", STUB_DRIVER),
    ];
    for (dir, name, text) in tools {
        fs::create_dir_all(dir).unwrap();
        let tool = dir.join(name);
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
