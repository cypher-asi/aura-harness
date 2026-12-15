//! Measures project snapshot builds on the real boxd: a first start
//! (light snapshot, then its full build in the background) and a start
//! after main moved on, replayed between two commits of a real project.
//! Ignored by default; it runs for tens of minutes and costs a 4 vCPU
//! builder for that long. Run with
//!
//! ```sh
//! AURA_LIVE_REPO=/path/to/a/clone/of/the/project \
//! cargo test -p aura-engine-cloud --test it -- live_snapshot_builds --ignored --nocapture
//! ```
//!
//! with `BOXD_API_KEY` set. `AURA_LIVE_FROM` and `AURA_LIVE_TO` name the
//! two commits (by default those of the 2026-12-12 build that kept two
//! members waiting 20 minutes). It builds on the hub's base snapshot,
//! read from `~/.aura/cloud/snapshots.json` (`AURA_LIVE_INDEX`), and
//! refuses to run when that record isn't the base this code would use,
//! so it never builds a base of its own. Its builders carry an install
//! label of their own; they and its project snapshot are deleted at the
//! end, and its builders delete themselves within two hours anyway.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use aura_engine_cloud::fleet::MemoryLedger;
use aura_engine_cloud::names::{install_selector, BASE_SNAPSHOT};
use aura_engine_cloud::snapshots::{
    base_fingerprint, AuraBinary, SnapshotBuilder, SnapshotIndex, SnapshotRecord, SnapshotSettings,
};
use aura_engine_cloud::{BoxdProvider, VmProvider};

const FROM: &str = "7c661f11cc0e45c73b6c1287115ec9cbcdc1fac9";
const TO: &str = "34366012d87857e0ce7ba6dec6c62fb330dbc074";

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A bare `origin` cloned from `repo` with `main` at `from`, and the hub's
/// checkout of it.
fn checkout(repo: &str, from: &str, tmp: &Path) -> (PathBuf, PathBuf) {
    let origin = tmp.join("origin.git");
    let hub = tmp.join("hub");
    git(tmp, &["clone", "-q", "--bare", repo, "origin.git"]);
    git(&origin, &["update-ref", "refs/heads/main", from]);
    git(&origin, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(tmp, &["clone", "-q", "origin.git", "hub"]);
    (origin, hub)
}

/// The hub's base record, refused unless it is the base this code builds
/// on: the test must never build one.
async fn hub_base(size: aura_config::MachineSize) -> SnapshotRecord {
    let index = std::env::var("AURA_LIVE_INDEX").map_or_else(
        |_| PathBuf::from(std::env::var("HOME").expect("HOME")).join(".aura/cloud/snapshots.json"),
        PathBuf::from,
    );
    let base = SnapshotIndex::load(&index)
        .await
        .records
        .remove(BASE_SNAPSHOT)
        .expect("the hub's index has no base record");
    let version = format!(
        "{}+protocol{}",
        env!("CARGO_PKG_VERSION"),
        aura_core_protocol::cloud::NODE_PROTOCOL
    );
    assert_eq!(
        base_fingerprint(size, &version),
        base.fingerprint,
        "the hub's base isn't the one this code builds on; refusing to build a base"
    );
    base
}

/// The project's record in `home`'s index.
async fn record(home: &Path, project: &str) -> SnapshotRecord {
    SnapshotIndex::load(&home.join("snapshots.json"))
        .await
        .records
        .remove(project)
        .expect("project record")
}

fn secs(since: Instant) -> u64 {
    since.elapsed().as_secs()
}

/// The two starts, timed.
async fn measure(builder: &Arc<SnapshotBuilder>, home: &Path, project: &str, dirs: (&Path, &Path)) {
    let (origin, hub) = dirs;
    let to = std::env::var("AURA_LIVE_TO").unwrap_or_else(|_| TO.into());

    let started = Instant::now();
    let first = builder
        .ensure_project(project, hub, None, false)
        .await
        .expect("first start");
    println!(
        "MEASURE first start waited {} s for {} v{} (light: {})",
        secs(started),
        first.name,
        first.version,
        first.light
    );
    builder.rebuilt(project).await;
    let full = record(home, project).await;
    println!(
        "MEASURE first full build ready after {} s: v{} light={} crates={:?}",
        secs(started),
        full.version,
        full.light,
        full.crates
    );
    assert!(!full.light, "the full build failed; see the log");

    git(origin, &["update-ref", "refs/heads/main", &to]);
    let started = Instant::now();
    let second = builder
        .ensure_project(project, hub, None, false)
        .await
        .expect("second start");
    println!(
        "MEASURE start after main moved waited {} s for v{}",
        secs(started),
        second.version
    );
    builder.rebuilt(project).await;
    let next = record(home, project).await;
    println!(
        "MEASURE next snapshot ready after {} s: v{} warm={} commit={:?}",
        secs(started),
        next.version,
        next.warm,
        next.commit
    );
    assert_eq!(next.commit.as_deref(), Some(to.as_str()));
}

/// A light-first builder on `provider`, labelled `install`, its index in
/// `home`.
fn measuring_builder(
    provider: &Arc<BoxdProvider>,
    config: &aura_config::CloudConfig,
    install: &str,
    home: &Path,
) -> Arc<SnapshotBuilder> {
    Arc::new(SnapshotBuilder::new(
        Arc::clone(provider) as Arc<dyn VmProvider>,
        Arc::new(MemoryLedger::default()),
        SnapshotSettings {
            install: install.to_string(),
            size: config.size,
            isolated: config.isolated,
            aura_version: env!("CARGO_PKG_VERSION").to_string(),
            binary: AuraBinary::Installed,
            request_builds: false,
            light_first: true,
        },
        home.to_path_buf(),
    ))
}

#[tokio::test]
#[ignore = "builds real snapshots on boxd for tens of minutes; needs BOXD_API_KEY and AURA_LIVE_REPO"]
async fn live_snapshot_builds() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("aura_engine_cloud=info")
        .with_writer(std::io::stderr)
        .try_init();
    let _ = aura_config::env_file::load();
    let config = aura_config::CloudConfig::from_env().expect("cloud settings");
    let repo = std::env::var("AURA_LIVE_REPO").expect("AURA_LIVE_REPO");
    let from = std::env::var("AURA_LIVE_FROM").unwrap_or_else(|_| FROM.into());
    let base = hub_base(config.size).await;

    let tmp = tempfile::tempdir().expect("tmp");
    let (origin, hub) = checkout(&repo, &from, tmp.path());
    let home = tmp.path().join("cloud");
    let mut index = SnapshotIndex::default();
    index.records.insert(BASE_SNAPSHOT.into(), base);
    index
        .save(&home.join("snapshots.json"))
        .await
        .expect("index");

    let nonce = &uuid::Uuid::new_v4().simple().to_string()[..6];
    let install = format!("live-measure-{nonce}");
    let project = format!("livemeasure{nonce}");
    let provider = Arc::new(BoxdProvider::from_config(&config).expect("provider"));
    let builder = measuring_builder(&provider, &config, &install, &home);

    let run = tokio::spawn({
        let (builder, home, project) = (Arc::clone(&builder), home.clone(), project.clone());
        async move { measure(&builder, &home, &project, (&origin, &hub)).await }
    })
    .await;

    if let Err(err) = builder.remove_project(&project).await {
        eprintln!("could not delete the project snapshot: {err}");
    }
    let left = provider
        .list(&[install_selector(&install)])
        .await
        .unwrap_or_default();
    for machine in left {
        eprintln!("deleting leftover builder {}", machine.name);
        let _ = provider.destroy(&machine.name).await;
    }
    run.expect("measurement");
}
