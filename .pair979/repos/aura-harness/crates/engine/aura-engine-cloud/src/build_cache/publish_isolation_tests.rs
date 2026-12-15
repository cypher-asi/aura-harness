//! A build runs apart from the node: only the allowlisted environment,
//! in its lane, with no hook of any clone the node runs git in, and its
//! output read only from where it belongs; only attested records count.

use std::path::Path;

use super::tests::{jail, runner_repo, BUILDS};
use super::{Publisher, Tick};
use crate::build_cache::store::unpack;
use crate::build_cache::{BuildRecord, CacheIndex, INDEX_FILE};
use crate::test_git::git;

/// What a build left, unpacked from the cache.
fn built(publisher: &Publisher, record: &BuildRecord) -> String {
    let store = publisher.store();
    let packed = std::fs::read(store.packed_path(&record.build)).unwrap_or_else(|e| panic!("{e}"));
    let bytes = unpack(&packed, 1 << 20).unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The variables a build may see: the jail's, its own and the shell's.
const ALLOWED: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_BUILD_JOBS",
    "CARGO_TERM_COLOR",
    "CARGO_NET_OFFLINE",
    "RUSTFLAGS",
    "LC_ALL",
    "TZ",
    "AURA_CLOUD_BINARY_OUT",
    "AURA_GIT_SHA",
    "AURA_SOURCE",
    "AURA_COMMIT",
    "AURA_DIR",
    "AURA_SCRIPT",
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
];

#[tokio::test]
async fn a_build_sees_only_the_allowlisted_environment_in_its_own_lane() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let script =
        "{ env | cut -d= -f1; printf 'home %s\\n' \"$HOME\"; } > \"$AURA_CLOUD_BINARY_OUT\"\n";
    let spec = runner_repo(top.path(), true, script);
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let Tick::Published(record) = publisher.tick().await else {
        panic!("not published");
    };
    let listing = built(&publisher, &record);
    let cache = publisher.store().dir().to_path_buf();
    for line in listing.lines() {
        if let Some(home) = line.strip_prefix("home ") {
            assert!(home.starts_with(&top.path().join("jail").display().to_string()));
            assert!(!Path::new(home).starts_with(&cache), "{home}");
            continue;
        }
        assert!(ALLOWED.contains(&line), "{line} isn't allowed: {listing}");
    }
}

#[tokio::test]
async fn no_hook_runs_in_the_mirror_or_the_source_clone() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let mirror = spec.repo.clone();
    let publisher = Publisher::provider(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(publisher.tick().await, Tick::Published(_)));
    let marker = top.path().join("hook-ran");
    let source = publisher.jail().source(publisher.store().dir());
    let hook = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
    for repo in [&mirror, &source] {
        let hooks = repo.join(".git/hooks");
        std::fs::create_dir_all(&hooks).unwrap_or_else(|e| panic!("{e}"));
        for name in ["reference-transaction", "post-checkout", "post-commit"] {
            let path = hooks.join(name);
            std::fs::write(&path, &hook).unwrap_or_else(|e| panic!("{e}"));
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&path, mode).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    let origin = top.path().join("origin");
    std::fs::write(origin.join("proj/new.txt"), "next").unwrap_or_else(|e| panic!("{e}"));
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-qm", "next"]);
    assert!(
        matches!(publisher.tick().await, Tick::Published(_)),
        "the new tip is fetched and built"
    );
    assert!(!marker.exists(), "a repository hook ran in the node's git");
}

#[tokio::test]
async fn an_output_that_is_a_link_is_never_read() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let key = top.path().join("queue/builds/key");
    let script = format!("ln -s '{}' \"$AURA_CLOUD_BINARY_OUT\"\n", key.display());
    let spec = runner_repo(top.path(), true, &script);
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let tick = publisher.tick().await;
    assert!(
        matches!(&tick, Tick::Failed(why) if why.contains("leads elsewhere")),
        "{tick:?}"
    );
    assert!(publisher.store().index().builds.is_empty());
}

#[tokio::test]
async fn a_record_the_node_did_not_attest_is_built_again() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let tip = {
        let out = crate::test_git::command()
            .arg("-C")
            .arg(&spec.repo)
            .args(["rev-parse", "origin/main"])
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let planted = CacheIndex {
        builds: vec![BuildRecord {
            build: "0123456789abcdef".into(),
            commit: tip.clone(),
            sha256: "0".repeat(64),
            size: 1,
            packed_size: 1,
            published_ms: 1,
            used_ms: 1,
            dir: "proj".into(),
            origin: crate::build_cache::BuildOrigin::Published,
            delta: None,
            toolchain: None,
            attestation: None,
        }],
        ..CacheIndex::default()
    };
    let store = publisher.store();
    let bytes = serde_json::to_vec(&planted).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(store.dir().join(INDEX_FILE), bytes).unwrap_or_else(|e| panic!("{e}"));
    let Tick::Published(record) = publisher.tick().await else {
        panic!("the planted record was taken as built");
    };
    assert_eq!(record.commit, tip);
    assert!(crate::build_cache::attest::is_attested(
        store.attest_key(),
        &record
    ));
}

/// The real sandbox, on a machine with sudo and systemd (a boxd machine):
/// the build runs as the build user, sees neither the node's home nor the
/// cache, has no network and can't sudo.
#[tokio::test]
#[ignore = "needs passwordless sudo and systemd: run on a boxd machine"]
async fn the_systemd_jail_holds_a_hostile_build() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let cache = top.path().join("queue/builds");
    let probe = format!(
        "{{ echo \"user $(id -un)\"\n\
         ls /home/boxd >/dev/null 2>&1 && echo 'home readable'\n\
         ls '{cache}' >/dev/null 2>&1 && echo 'cache readable'\n\
         touch '{cache}/index.json' 2>/dev/null && echo 'cache writable'\n\
         sudo -n true 2>/dev/null && echo 'sudo works'\n\
         curl -s -m 5 -o /dev/null https://github.com && echo 'network'\n\
         touch /usr/local/bin/x 2>/dev/null && echo 'system writable'\n\
         {{ [ -w /run/docker.sock ] || [ -w /var/run/docker.sock ]; }} && echo 'docker socket'\n\
         env | grep -q bxds_ && echo 'placeholder'\n\
         echo done; }} > \"$AURA_CLOUD_BINARY_OUT\"\n",
        cache = cache.display()
    );
    let spec = runner_repo(top.path(), true, &probe);
    let publisher = Publisher::open(spec, super::Jail::system()).unwrap_or_else(|e| panic!("{e}"));
    let tick = publisher.tick().await;
    let Tick::Published(record) = tick else {
        let log = std::fs::read_to_string(cache.join("build.log")).unwrap_or_default();
        panic!("{tick:?}\n{log}");
    };
    let report = built(&publisher, &record);
    assert_eq!(report, "user aura-build\ndone\n", "{report}");
}

/// The real sandbox builds a crate with a dependency and a pinned
/// toolchain: the fetch step installs the toolchain and the crates, and
/// the build step builds offline.
#[tokio::test]
#[ignore = "needs sudo, systemd and network: run on a boxd machine"]
async fn the_systemd_jail_fetches_then_builds_offline() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let script = "cargo build --offline --locked --target-dir target/cloud\n\
                  cp target/cloud/debug/probe \"$AURA_CLOUD_BINARY_OUT\"\n";
    let spec = runner_repo(top.path(), true, script);
    let origin = top.path().join("origin");
    let files = [
        ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.100.1\"\ncomponents = [\"rustfmt\"]\nprofile = \"minimal\"\n"),
        ("proj/Cargo.toml", "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncfg-if = \"=1.0.0\"\n"),
        ("proj/src/main.rs", "fn main() { cfg_if::cfg_if! { if #[cfg(unix)] { println!(\"probe\"); } } }\n"),
        ("proj/.gitignore", "target/\n"),
    ];
    for (path, text) in files {
        let file = origin.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(&origin)).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(file, text).unwrap_or_else(|e| panic!("{e}"));
    }
    let lock = std::process::Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(origin.join("proj"))
        .status();
    if !matches!(lock, Ok(s) if s.success()) {
        let online = std::process::Command::new("cargo")
            .arg("generate-lockfile")
            .current_dir(origin.join("proj"))
            .status()
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(online.success());
    }
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-qm", "a crate"]);
    git(&spec.repo, &["fetch", "-q", "origin"]);
    let cache = top.path().join("queue/builds");
    let publisher = Publisher::open(spec, super::Jail::system()).unwrap_or_else(|e| panic!("{e}"));
    let tick = publisher.tick().await;
    let Tick::Published(record) = tick else {
        let log = std::fs::read_to_string(cache.join("build.log")).unwrap_or_default();
        panic!("{tick:?}\n{log}");
    };
    assert!(record.toolchain.is_some());
    assert!(record.size > 10_000, "{record:?}");
}

/// A provider's spec over a local origin whose `main` is `commit` of
/// the checkout at `source`, made under `top`.
fn provider_of(
    top: &Path,
    source: &str,
    commit: &str,
) -> aura_exec_merge_queue::runner::RunnerSpec {
    let origin = top.join("origin");
    let queue = top.join("queue");
    std::fs::create_dir_all(&queue).unwrap_or_else(|e| panic!("{e}"));
    git(top, &["clone", "-q", "--bare", source, "origin"]);
    git(&origin, &["update-ref", "refs/heads/main", commit]);
    git(
        &queue,
        &["clone", "-q", &origin.display().to_string(), "repo"],
    );
    aura_exec_merge_queue::runner::RunnerSpec {
        repository_id: None,
        repo: queue.join("repo"),
        work: queue.join("work"),
        remote: "origin".into(),
        owner: "runner:test".into(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    }
}

/// This checkout's top folder and its `HEAD`.
fn this_checkout() -> (String, String) {
    let output = crate::test_git::command()
        .arg("-C")
        .arg(env!("CARGO_MANIFEST_DIR"))
        .args(["rev-parse", "--show-toplevel", "HEAD"])
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut lines = text.lines().map(str::to_string);
    let (Some(top), Some(head)) = (lines.next(), lines.next()) else {
        panic!("not in a git checkout: {text}");
    };
    (top, head)
}

/// Whether `record`'s binary, unpacked under `top`, answers `--help`.
fn runs(publisher: &Publisher, record: &BuildRecord, top: &Path) -> bool {
    let packed = std::fs::read(publisher.store().packed_path(&record.build))
        .unwrap_or_else(|e| panic!("{e}"));
    let binary = top.join("aura");
    let bytes = unpack(&packed, 1 << 30).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&binary, bytes).unwrap_or_else(|e| panic!("{e}"));
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&binary, mode).unwrap_or_else(|e| panic!("{e}"));
    std::process::Command::new(&binary)
        .arg("--help")
        .output()
        .is_ok_and(|out| out.status.success())
}

/// The real sandbox builds this repository's aura, as a provider does a
/// target's tip: the commit checked out here (or `AURA_JAIL_BUILD_COMMIT`)
/// as `main` of a local origin, its toolchain and crates fetched, then
/// `scripts/build-cloud-binary.sh` offline. The record is attested and its
/// binary runs. Takes as long as a cold build of aura; prints how long.
#[tokio::test]
#[ignore = "a full cold build of aura: sudo, systemd and network on a boxd machine"]
async fn the_systemd_jail_builds_aura() {
    let (source, head) = this_checkout();
    let commit = std::env::var("AURA_JAIL_BUILD_COMMIT").unwrap_or(head);
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = provider_of(top.path(), &source, &commit);
    let publisher = Publisher::provider(spec, super::Jail::system())
        .unwrap_or_else(|e| panic!("{e}"))
        .with_timeout(std::time::Duration::from_secs(3 * 60 * 60));
    let started = std::time::Instant::now();
    let tick = publisher.tick().await;
    let took = started.elapsed();
    let Tick::Published(record) = tick else {
        let log = std::fs::read_to_string(publisher.store().dir().join("build.log"));
        panic!("{tick:?} after {took:?}\n{}", log.unwrap_or_default());
    };
    println!("built {commit} in the jail in {} s", took.as_secs());
    assert_eq!(record.commit, commit);
    assert!(crate::build_cache::attest::is_attested(
        publisher.store().attest_key(),
        &record
    ));
    assert!(
        runs(&publisher, &record, top.path()),
        "the build doesn't run"
    );
}
