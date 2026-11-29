use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::*;

const FULL: DiskSpace = DiskSpace {
    free_bytes: 0,
    total_bytes: 98 * GB,
};
const ROOMY: DiskSpace = DiskSpace {
    free_bytes: 60 * GB,
    total_bytes: 98 * GB,
};

#[test]
fn space_is_low_below_ten_gb_or_fifteen_percent_and_never_when_unknown() {
    let space = |free_bytes, total_bytes| DiskSpace {
        free_bytes,
        total_bytes,
    };
    let cases = [
        (space(9 * GB, 1000 * GB), true, "under 10 GB"),
        (space(10 * GB, 50 * GB), false, "10 GB and 20%"),
        (space(14 * GB, 98 * GB), true, "under 15%"),
        (space(15 * GB, 98 * GB), false, "over 15%"),
        (space(0, 0), false, "unknown disk"),
    ];
    for (space, low, why) in cases {
        assert_eq!(space.is_low(), low, "{why}");
    }
}

#[test]
fn sizes_read_in_gb_and_a_full_disk_is_told_by_its_error() {
    assert_eq!(gb(6_240_000_000), "6.2 GB");
    assert_eq!(gb(41_400_000_000), "41 GB");
    assert_eq!(gb(0), "0.0 GB");
    let freed = Freed::between(
        DiskSpace {
            free_bytes: 11 * GB,
            total_bytes: 98 * GB,
        },
        DiskSpace {
            free_bytes: 52 * GB,
            total_bytes: 98 * GB,
        },
    );
    assert_eq!(
        freed.note(),
        "Freed 41 GB of build files (target/); 52 GB free of 98 GB now."
    );
    assert!(is_disk_full(
        "Failed to record user prompt: IO error: No space left on device (os error 28)"
    ));
    assert!(!is_disk_full("API error (status 503)"));
}

/// A project as an agent leaves it: sources, git, build files, and a
/// folder outside the workspace that a symlink under `target/` points to.
struct Workspace {
    _dir: tempfile::TempDir,
    root: PathBuf,
    outside: PathBuf,
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    fs::write(path, text).expect("write");
}

fn age(path: &Path, by: Duration) {
    let file = fs::File::options().write(true).open(path).expect("open");
    file.set_modified(SystemTime::now() - by).expect("mtime");
}

fn workspace() -> Workspace {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    let outside = dir.path().join("outside");
    write(&root.join("src/main.rs"), "fn main() {}");
    write(&root.join("Cargo.toml"), "[package]");
    write(&root.join(".git/HEAD"), "ref: refs/heads/main");
    write(&root.join("target/debug/incremental/a/b.o"), "obj");
    write(&root.join("target/release/incremental/c.o"), "obj");
    write(&root.join("target/debug/deps/old.rlib"), "old");
    age(
        &root.join("target/debug/deps/old.rlib"),
        Duration::from_secs(4 * 86_400),
    );
    write(&root.join("target/debug/deps/new.rlib"), "new");
    write(&outside.join("incremental/keep.o"), "not ours");
    write(&outside.join("deps/keep.rlib"), "not ours");
    age(
        &outside.join("deps/keep.rlib"),
        Duration::from_secs(9 * 86_400),
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("target/linked")).expect("symlink");
    Workspace {
        _dir: dir,
        root,
        outside,
    }
}

impl Workspace {
    /// The sources, git and the folder outside are as written.
    fn assert_untouched(&self) {
        let read = |path: &Path| fs::read_to_string(path).expect("kept");
        assert_eq!(read(&self.root.join("src/main.rs")), "fn main() {}");
        assert_eq!(read(&self.root.join("Cargo.toml")), "[package]");
        assert_eq!(read(&self.root.join(".git/HEAD")), "ref: refs/heads/main");
        assert_eq!(read(&self.outside.join("incremental/keep.o")), "not ours");
        assert_eq!(read(&self.outside.join("deps/keep.rlib")), "not ours");
    }

    fn has(&self, path: &str) -> bool {
        self.root.join(path).exists()
    }
}

#[test]
fn a_low_disk_loses_incremental_and_stale_deps_but_never_sources_or_git() {
    let ws = workspace();
    let measured = std::cell::Cell::new(0);
    let freed = clean_if_low(&ws.root, |_| {
        measured.set(measured.get() + 1);
        if measured.get() == 1 {
            FULL
        } else {
            ROOMY
        }
    })
    .expect("cleaned");

    assert_eq!(freed.freed_bytes, 60 * GB);
    assert!(!ws.has("target/debug/incremental"));
    assert!(!ws.has("target/release/incremental"));
    assert!(!ws.has("target/debug/deps/old.rlib"), "stale");
    assert!(ws.has("target/debug/deps/new.rlib"), "fresh");
    ws.assert_untouched();
}

#[test]
fn a_roomy_disk_is_left_alone() {
    let ws = workspace();
    assert_eq!(clean_if_low(&ws.root, |_| ROOMY), None);
    assert!(ws.has("target/debug/incremental/a/b.o"));
    assert!(ws.has("target/debug/deps/old.rlib"));
    ws.assert_untouched();
}

#[cfg(unix)]
#[test]
fn a_target_that_is_a_symlink_is_not_cleaned() {
    let ws = workspace();
    let linked = ws.root.join("linked-ws");
    fs::create_dir_all(&linked).expect("dir");
    std::os::unix::fs::symlink(&ws.outside, linked.join("target")).expect("symlink");
    assert_eq!(clean_if_low(&linked, |_| FULL), None);
    ws.assert_untouched();
}

/// Run [`cleanup_script`] on `ws` with `low`, as the hub runs it.
fn run_script(ws: &Workspace, low: LowDisk) -> Freed {
    let script = cleanup_script(Some(ws.root.to_str().expect("utf-8")), low).expect("script");
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .output()
        .expect("sh");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_cleanup(&String::from_utf8_lossy(&out.stdout)).expect("its numbers")
}

#[cfg(unix)]
#[test]
fn the_hubs_script_deletes_debug_deps_only_while_space_stays_low() {
    let always_low = LowDisk {
        min_free_bytes: u64::MAX / 4,
        min_free_percent: 100,
    };
    let ws = workspace();
    let freed = run_script(&ws, always_low);
    assert!(freed.total_bytes > 0, "df was read");
    assert!(!ws.has("target/debug/incremental"));
    assert!(!ws.has("target/release/incremental"));
    assert!(!ws.has("target/debug/deps"), "still low: deps go too");
    ws.assert_untouched();

    let never_low = LowDisk {
        min_free_bytes: 0,
        min_free_percent: 0,
    };
    let ws = workspace();
    run_script(&ws, never_low);
    assert!(!ws.has("target/debug/incremental"));
    assert!(
        ws.has("target/debug/deps/old.rlib"),
        "room enough: deps stay"
    );
    ws.assert_untouched();
}

#[test]
fn the_script_refuses_a_path_it_cannot_quote_and_its_output_is_read() {
    assert_eq!(cleanup_script(Some("/work'space"), LowDisk::DEFAULT), None);
    assert_eq!(cleanup_script(Some("workspace"), LowDisk::DEFAULT), None);
    // Without `$AURA_WORKSPACE` nothing is cleaned, and nothing is freed.
    let script = cleanup_script(None, LowDisk::DEFAULT).expect("script");
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .env_remove("AURA_WORKSPACE")
        .output()
        .expect("sh");
    let freed = parse_cleanup(&String::from_utf8_lossy(&out.stdout)).expect("numbers");
    assert_eq!(freed.freed_bytes, 0);
    let freed = parse_cleanup("noise\n1024 4096 8192\n").expect("numbers");
    assert_eq!(freed.freed_bytes, 3072 * 1024);
    assert_eq!(freed.free_bytes, 4096 * 1024);
    assert_eq!(freed.total_bytes, 8192 * 1024);
    assert_eq!(parse_cleanup("1024 \n"), None);
}
