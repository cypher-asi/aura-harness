//! A turn that failed on a full disk: the hub cleans the machine's build
//! files over boxd exec and retries the turn once, never more, and never
//! touches sources or git.

use super::reconnects::place_on;
use super::*;
use crate::hub::disk_full::retry_once_if_disk_full;
use crate::MachineStatus;
use std::sync::atomic::{AtomicUsize, Ordering};

const FULL: &str = "node n1 turn failed: Failed to record user prompt: IO error: No space left on \
                    device (os error 28): /var/lib/aura/db/000199.log";
const MACHINE: &str = "aura-sc01-0101";

/// A project on a machine as agents leave it: sources, git and build files.
fn machine_workspace(root: &Path) -> PathBuf {
    let ws = root.join("workspace");
    for (path, text) in [
        ("src/main.rs", "fn main() {}"),
        (".git/HEAD", "ref: refs/heads/main"),
        ("target/debug/incremental/a/b.o", "obj"),
        ("target/release/incremental/c.o", "obj"),
        ("target/debug/deps/x.rlib", "rlib"),
    ] {
        let path = ws.join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("write");
    }
    ws
}

fn assert_sources_kept(ws: &Path) {
    let read = |path: &str| std::fs::read_to_string(ws.join(path)).expect("kept");
    assert_eq!(read("src/main.rs"), "fn main() {}");
    assert_eq!(read(".git/HEAD"), "ref: refs/heads/main");
}

/// Run the machine's execs against `ws` for real, but answer the disk
/// figures as a full disk that `freed_kib` was freed on.
fn run_execs_in(fake: &FakeProvider, ws: &Path, freed_kib: u64) {
    let ws = ws.to_path_buf();
    fake.on_exec(Arc::new(move |_, command, _| {
        let out = std::process::Command::new("sh")
            .args(["-c", command])
            .env("AURA_WORKSPACE", &ws)
            .output()
            .expect("sh");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        crate::ExecOutput {
            exit_code: 0,
            stdout: format!("0 {freed_kib} 95703125\n").into_bytes(),
            stderr: Vec::new(),
        }
    }));
}

/// A hub whose agent's machine has its workspace in a temp dir.
struct Placed {
    hub: Arc<CloudHub>,
    fake: FakeProvider,
    hex: String,
    ws: PathBuf,
    _dir: tempfile::TempDir,
}

async fn placed_hub(freed_kib: u64) -> Placed {
    let (hub, fake, dir) = hub();
    let agent = AgentId::new([3; 32]);
    place_on(&hub, &fake, agent, MACHINE, MachineStatus::Running).await;
    let ws = machine_workspace(dir.path());
    run_execs_in(&fake, &ws, freed_kib);
    Placed {
        hub,
        fake,
        hex: agent.to_hex(),
        ws,
        _dir: dir,
    }
}

impl Placed {
    fn execs(&self) -> usize {
        self.fake.calls_matching(&format!("Exec({MACHINE}")).len()
    }
}

fn warnings(rx: &mut mpsc::Receiver<RemoteEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            RemoteEvent::Warning(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_hub_cleans_a_machines_build_files_over_exec_and_keeps_sources() {
    let p = placed_hub(40_000_000).await;

    let freed = p.hub.free_build_space(&p.hex).await.expect("cleaned");

    assert_eq!(freed.freed_bytes, 40_000_000 * 1024);
    assert!(!p.ws.join("target/debug/incremental").exists());
    assert!(!p.ws.join("target/release/incremental").exists());
    assert_sources_kept(&p.ws);
    assert_eq!(p.execs(), 1, "one exec on the machine");
}

#[tokio::test]
async fn a_turn_that_failed_on_a_full_disk_is_retried_once_after_the_cleanup() {
    let p = placed_hub(40_000_000).await;
    let (tx, mut rx) = mpsc::channel(16);
    let tries = AtomicUsize::new(0);
    let tries = &tries;

    let first: Result<&str, String> = Err(FULL.to_string());
    let ended = retry_once_if_disk_full(
        first,
        |tried| tried.as_ref().err().cloned(),
        || p.hub.free_build_space(&p.hex),
        |_| async move {
            tries.fetch_add(1, Ordering::SeqCst);
            // The retry fails the same way: it is what the turn ends on.
            Err::<&str, String>(FULL.to_string())
        },
        &tx,
    )
    .await;

    assert_eq!(ended, Err(FULL.to_string()));
    assert_eq!(tries.load(Ordering::SeqCst), 1, "retried once, never twice");
    assert_eq!(p.execs(), 1);
    assert!(!p.ws.join("target/debug/incremental").exists());
    assert_sources_kept(&p.ws);
    let said = warnings(&mut rx);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("Freed 41 GB of build files"),
        "{}",
        said[0]
    );
    assert!(said[0].contains("Retrying the turn once"), "{}", said[0]);
}

#[tokio::test]
async fn the_retry_is_what_the_turn_ends_on_when_it_works() {
    let p = placed_hub(40_000_000).await;
    let (tx, _rx) = mpsc::channel(16);
    let first: Result<&str, String> = Err(FULL.to_string());
    let ended = retry_once_if_disk_full(
        first,
        |tried| tried.as_ref().err().cloned(),
        || p.hub.free_build_space(&p.hex),
        |_| async { Ok::<&str, String>("done") },
        &tx,
    )
    .await;
    assert_eq!(ended, Ok("done"));
}

#[tokio::test]
async fn nothing_freed_or_another_failure_runs_no_retry() {
    let p = placed_hub(0).await;
    let (tx, mut rx) = mpsc::channel(16);
    let tries = AtomicUsize::new(0);
    let tries = &tries;
    let again = |tried: Result<&'static str, String>| async move {
        tries.fetch_add(1, Ordering::SeqCst);
        tried
    };

    let first: Result<&str, String> = Err(FULL.to_string());
    let failure = |tried: &Result<&str, String>| tried.as_ref().err().cloned();
    let ended = retry_once_if_disk_full(
        first,
        failure,
        || p.hub.free_build_space(&p.hex),
        again,
        &tx,
    )
    .await;
    assert_eq!(
        ended,
        Err(FULL.to_string()),
        "nothing freed: it fails as before"
    );
    let said = warnings(&mut rx);
    assert!(said[0].contains("no build files under target/"), "{said:?}");

    let other: Result<&str, String> = Err("API error (status 503)".to_string());
    let ended = retry_once_if_disk_full(
        other,
        failure,
        || p.hub.free_build_space(&p.hex),
        again,
        &tx,
    )
    .await;
    assert_eq!(ended, Err("API error (status 503)".to_string()));
    assert_eq!(tries.load(Ordering::SeqCst), 0, "never retried");
    assert_eq!(p.execs(), 1, "a failure not about disk cleans nothing");
}
