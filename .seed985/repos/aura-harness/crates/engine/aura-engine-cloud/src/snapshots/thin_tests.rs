//! A build on the project's last snapshot uploads only the commits that
//! snapshot lacks, or nothing when it has them all, and says why when the
//! whole history goes instead.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;

use super::tests::{git, project};
use super::thin::{thin_from, thin_history, Full};
use super::{AuraBinary, SnapshotBuilder, SnapshotSettings};
use crate::boot::BootReporter;
use crate::delta::BuildSource;
use crate::fake::FakeProvider;
use crate::fleet::MemoryLedger;
use crate::workspace::SNAPSHOT_BUNDLE;
use crate::ExecOutput;
use aura_config::MachineSize;

/// A builder of `fake` in `home`, light first or not.
fn builder(fake: &FakeProvider, home: &Path, light_first: bool) -> Arc<SnapshotBuilder> {
    Arc::new(SnapshotBuilder::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        SnapshotSettings {
            install: "inst-1".to_string(),
            size: MachineSize::S4x16,
            isolated: true,
            aura_version: "0.1.0".to_string(),
            binary: AuraBinary::Installed,
            request_builds: false,
            light_first,
        },
        home.join("cloud"),
    ))
}

/// A project whose `main` is on a local `origin`; returns it and origin.
fn project_with_origin() -> (tempfile::TempDir, tempfile::TempDir) {
    let origin = tempfile::tempdir().expect("origin");
    git(origin.path(), &["init", "-q", "--bare"]);
    git(origin.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let hub = project();
    let url = origin.path().to_string_lossy().to_string();
    git(hub.path(), &["remote", "add", "origin", &url]);
    git(
        hub.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    (hub, origin)
}

/// The bundle each workspace script found on its builder, `None` for a
/// script that found none.
type Seen = Arc<Mutex<Vec<Option<Vec<u8>>>>>;

/// A fake that keeps what [`Seen`] holds.
fn recording() -> (FakeProvider, Seen) {
    let fake = FakeProvider::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (handle, kept) = (fake.clone(), Arc::clone(&seen));
    fake.on_exec(Arc::new(move |machine, command, _| {
        if command.contains("refs/aura/hub-head") {
            kept.lock().push(handle.file(machine, SNAPSHOT_BUNDLE));
        }
        ExecOutput::default()
    }));
    (fake, seen)
}

#[tokio::test]
async fn a_warm_build_uploads_only_the_commits_since_the_last_snapshot() {
    let (hub, _origin) = project_with_origin();
    let home = tempfile::tempdir().expect("home");
    let (fake, seen) = recording();
    let builder = builder(&fake, home.path(), false);
    let first = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("build");
    let since = first.commit.clone().expect("commit");

    std::fs::write(hub.path().join("Cargo.lock"), "v2").expect("write");
    git(hub.path(), &["commit", "-qam", "v2"]);
    git(
        hub.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/main"],
    );
    builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("start");
    builder.rebuilt("p1").await;

    let seen = seen.lock().clone();
    assert_eq!(seen.len(), 2, "the first build and the warm one");
    let full = seen[0].as_ref().expect("the whole history");
    let thin = seen[1].as_ref().expect("the new commits");
    assert!(
        !String::from_utf8_lossy(full).contains(&format!("\n-{since}")),
        "the first build needs nothing"
    );
    assert!(
        String::from_utf8_lossy(thin).contains(&format!("\n-{since}")),
        "the warm build's bundle needs the last snapshot's commit"
    );
    let next = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("cached");
    assert_eq!(next.warm, 1);
}

#[tokio::test]
async fn a_full_build_on_a_light_snapshot_uploads_nothing() {
    let (hub, _origin) = project_with_origin();
    let home = tempfile::tempdir().expect("home");
    let (fake, seen) = recording();
    let builder = builder(&fake, home.path(), true);
    let light = builder
        .ensure_project("p1", hub.path(), None, false)
        .await
        .expect("light");
    assert!(light.light);
    builder.rebuilt("p1").await;

    let seen = seen.lock();
    assert_eq!(seen.len(), 2, "the light build and the full one");
    assert!(seen[0].is_some(), "the light build gets the history");
    assert!(seen[1].is_none(), "the full build needs no bundle");
    let uploads = fake
        .calls_matching("Upload(")
        .into_iter()
        .filter(|call| call.contains(SNAPSHOT_BUNDLE))
        .count();
    assert_eq!(uploads, 1);
}

/// A build source at `commit`, from `upstream` when given.
fn source(commit: &str, upstream: Option<&str>, start: bool) -> BuildSource {
    BuildSource {
        commit: commit.to_string(),
        upstream: upstream.map(str::to_string),
        note: None,
        start,
    }
}

/// `dir`'s HEAD commit.
fn head(dir: &Path) -> String {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

const UPSTREAM: &str = "refs/remotes/origin/main";

/// The URL only reaches the fake builder. Both revisions and the tracking
/// ref live in the disposable project; no network access is needed.
async fn direct_builds(fail_fetch: bool) {
    use super::project::Wanted;

    let hub = project();
    let dir = hub.path();
    git(
        dir,
        &["remote", "add", "origin", "git@github.com:example/demo.git"],
    );
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    fake.on_exec(Arc::new(move |_, command, _| ExecOutput {
        exit_code: i32::from(fail_fetch && command.contains("git cat-file -t")),
        ..ExecOutput::default()
    }));
    let builder = builder(&fake, home.path(), false);
    let base = builder.ensure_base().await.expect("base");
    let mut last = None;
    for cold in [true, false] {
        if !cold {
            git(dir, &["commit", "-q", "--allow-empty", "-m", "next"]);
        }
        git(dir, &["update-ref", UPSTREAM, "HEAD"]);
        let commit = head(dir);
        let wanted = Wanted {
            project_id: "p1".into(),
            project_dir: dir.to_path_buf(),
            base: base.clone(),
            command: "true".into(),
            default: false,
            fingerprint: commit.clone(),
            parts: Default::default(),
            from: source(&commit, Some(UPSTREAM), false),
        };
        let (boot, mut rx) = BootReporter::channel();
        let source = builder.project_source(&wanted, None).await.expect("source");
        let built = match &last {
            None => builder.build_project_retried("p1", source, &boot).await,
            Some(record) => builder.build_project_on("p1", source, record, &boot).await,
        }
        .expect("snapshot");
        assert_eq!(built.commit.as_ref(), Some(&commit));
        assert_eq!(built.warm, u32::from(!cold));
        last = Some(built);

        let shown = super::tests::Shown::drain(&mut rx);
        check_transfer(&shown, &commit, cold, fail_fetch);
    }
    check_uploads(&fake, fail_fetch);
}

fn check_uploads(fake: &FakeProvider, fail_fetch: bool) {
    let uploads = fake
        .calls_matching("Upload(")
        .into_iter()
        .filter(|call| call.contains(SNAPSHOT_BUNDLE))
        .count();
    assert_eq!(uploads, if fail_fetch { 2 } else { 0 });
}

#[tokio::test]
async fn direct_success_skips_full_and_thin_preparation_and_upload() {
    direct_builds(false).await;
}

#[tokio::test]
async fn direct_failure_falls_back_to_full_then_thin() {
    direct_builds(true).await;
}

#[test]
fn the_reason_the_whole_history_goes_is_chosen_before_bundling() {
    let cases = [
        (Some(UPSTREAM), false, None, Err(Full::NoSnapshotCommit)),
        (Some(UPSTREAM), true, Some("c0"), Err(Full::StartCommit)),
        (None, true, Some("c0"), Err(Full::StartCommit)),
        (None, false, Some("c0"), Err(Full::NoUpstream)),
        (Some(UPSTREAM), false, Some("c0"), Ok((UPSTREAM, "c0"))),
    ];
    for (upstream, start, since, wanted) in cases {
        let from = source("c1", upstream, start);
        assert_eq!(
            thin_from(&from, since),
            wanted,
            "upstream {upstream:?}, start {start}, since {since:?}"
        );
    }
}

#[test]
fn every_reason_logs_its_own_word() {
    let reasons = [
        Full::OnBase,
        Full::Resumed,
        Full::NoSnapshotCommit,
        Full::NoUpstream,
        Full::StartCommit,
        Full::BundleFailed,
        Full::OtherCommit,
    ];
    let words: HashSet<&str> = reasons.iter().map(|reason| reason.as_str()).collect();
    assert_eq!(words.len(), reasons.len());
}

#[tokio::test]
async fn a_thin_bundle_that_cant_be_used_says_why() {
    let (hub, _origin) = project_with_origin();
    let since = head(hub.path());
    let boot = BootReporter::none();
    let from = source(&since, Some(UPSTREAM), false);
    let thin = thin_history(hub.path(), &from, Some(&since), &boot)
        .await
        .unwrap_or_else(|reason| panic!("thin bundle: {reason:?}"));
    let other = thin.clone().into_bundle(Some("0000"));
    assert!(matches!(other, Err(Full::OtherCommit)));
    assert_eq!(thin.into_bundle(Some(&since)), Ok(None));

    let unknown = "f".repeat(40);
    let failed = thin_history(hub.path(), &from, Some(&unknown), &boot).await;
    assert!(matches!(failed, Err(Full::BundleFailed)));
    let from_head = source(&since, None, false);
    let headless = thin_history(hub.path(), &from_head, Some(&since), &boot).await;
    assert!(matches!(headless, Err(Full::NoUpstream)));
}

fn check_transfer(shown: &super::tests::Shown, commit: &str, cold: bool, fail_fetch: bool) {
    let fetch = shown
        .lines
        .iter()
        .position(|line| line.contains("git cat-file -t"))
        .expect("direct fetch");
    assert!(shown.lines[fetch].contains(commit));
    assert_eq!(shown.lines[fetch].contains("git init"), cold);
    let checkout = shown
        .lines
        .iter()
        .position(|line| line.contains("refs/aura/hub-head"))
        .expect("checkout");
    assert!(checkout > fetch);
    assert!(shown.lines[checkout].contains(&format!("--detach {commit}")));
    let bundled: Vec<_> = shown
        .waits
        .iter()
        .flatten()
        .filter(|what| what.starts_with("bundling "))
        .collect();
    if fail_fetch {
        assert_eq!(bundled.len(), 1);
        assert_eq!(bundled[0].contains("since"), !cold);
        assert!(shown.lines[checkout].contains(SNAPSHOT_BUNDLE));
    } else {
        assert!(bundled.is_empty(), "prepared history: {bundled:?}");
        assert!(shown.lines[checkout].contains(&format!("git update-ref {UPSTREAM} {commit}")));
    }
}
