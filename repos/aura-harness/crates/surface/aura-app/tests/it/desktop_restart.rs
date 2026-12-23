//! Two headless desktop sessions in distinct processes, sharing only the
//! persisted profile and the parent's disposable fleet. No live credentials.
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod fleet;
mod node;

use aura_app::session::{test_support, SessionOptions};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const ASSIGNMENT: &str = "af3700c818de";
const INBOX: &str = "profile/inbox-owed.json";
const PLACEMENTS: &str = "profile/cloud/placements.json";

struct Desktop(Child);

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        self.0.wait().expect("reap desktop");
    }
}

impl Desktop {
    fn launch(root: &Path, base: &str, phase: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "desktop_restart::desktop",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(root.join("project"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", root)
            .env("USERPROFILE", root)
            .env("AURA_HOME", root.join("profile"))
            .env("AURA_STATE_KEY_FILE", root.join("state.key"))
            .env("AURA_DEFAULT_MODEL", "claude-sonnet-4-5")
            .env("BOXD_TOKEN", "fixture-only")
            .env("BOXD_API_URL", base)
            .env("BOXD_BASE_URL", base)
            .env("RESTART_NODE", base)
            .env("RESTART_PHASE", phase)
            .spawn()
            .expect("launch desktop");
        eprintln!("{phase} desktop pid={}", child.id());
        Self(child)
    }

    fn until(&mut self, root: &Path, stage: &str, ready: impl Fn() -> bool) {
        let start = Instant::now();
        while !ready() {
            assert!(
                self.0.try_wait().unwrap().is_none(),
                "desktop exited before {stage}"
            );
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "waiting for {stage}: fleet={}, requests={}, inbox={}, placements={}",
                read(root, "fleet"),
                read(root, "requests"),
                read(root, INBOX),
                read(root, PLACEMENTS)
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn read(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).unwrap_or_default()
}

#[test]
#[ignore = "subprocess entry point for the restart test only"]
fn desktop() {
    let Ok(base) = std::env::var("RESTART_NODE") else {
        return;
    };
    assert!(base
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .parse::<u16>()
        .is_ok());
    let root = PathBuf::from(std::env::var_os("HOME").unwrap());
    assert_eq!(std::env::current_dir().unwrap(), root.join("project"));
    let profile = root.join("profile");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    if std::env::var("RESTART_PHASE").unwrap() == "first" {
        seed(&runtime, &root, &profile);
    }
    runtime.block_on(async move {
        let args = SessionOptions {
            dir: Some(profile),
            provider: "mock".into(),
            ..SessionOptions::default()
        };
        let mut ui = test_support::start_with_fleet(&args, fleet::provider(root, base))
            .await
            .unwrap();
        while ui.commands.recv().await.is_some() {}
    });
}

/// Start with an assigned prompt waiting in the desktop queue. Only the
/// desktop may take the assignment or write a turn mark.
fn seed(runtime: &tokio::runtime::Runtime, root: &Path, profile: &Path) {
    fs::create_dir_all(profile.join("cloud")).unwrap();
    let db = aura_app::session_helpers::resolve_store_path(profile);
    let store = runtime
        .block_on(aura_app::local_store::open(profile, &db))
        .unwrap();
    let rows = aura_store_db::AgentStore::for_store(&store);
    let project = root.join("project");
    let mut registry =
        aura_app::agent_registry::AgentRegistry::open(rows, profile, &project).unwrap();
    let agent = registry.active().agent_id().to_hex();
    let sender = registry.create(None).unwrap().agent_id().to_hex();
    let prompt = format!("COO2: Restart\n(inbox assignment {ASSIGNMENT} from COO2, coordinator)\n\nCheck the workspace.");
    let inbox = json!({"version":2,"outbox":[],"owed":[{
        "agent":agent,"id":ASSIGNMENT,"kind":"assignment","from":sender,
        "thread":"restart","subject":"Restart","withdrawn":false
    }],"queued":[{"agent":agent,"text":prompt}]});
    let placement = json!({"agents":{(agent.clone()):{
        "zns":"0://terminal/re36","name":"re36","project":"p1",
        "project_dir":project,"machine":fleet::MACHINE
    }}});
    fs::write(root.join("agent"), agent).unwrap();
    fs::write(root.join(INBOX), inbox.to_string()).unwrap();
    fs::write(root.join(PLACEMENTS), placement.to_string()).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {:?}", out.stderr);
    String::from_utf8(out.stdout).unwrap()
}

const TRACKED: &[u8] = b"\0edited\xff\r\n";
const NEW: &[u8] = b"unsaved\x80\0\n";

fn dirty(dir: &Path) {
    fs::create_dir(dir).unwrap();
    git(dir, &["init", "-q"]);
    fs::write(dir.join("tracked"), "base").unwrap();
    git(dir, &["add", "tracked"]);
    git(
        dir,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "base",
        ],
    );
    fs::write(dir.join("tracked"), TRACKED).unwrap();
    fs::write(dir.join("untracked"), NEW).unwrap();
    check_dirty(dir);
}

fn check_dirty(dir: &Path) {
    assert_eq!(fs::read(dir.join("tracked")).unwrap(), TRACKED);
    assert_eq!(fs::read(dir.join("untracked")).unwrap(), NEW);
    assert_eq!(
        git(
            dir,
            &["status", "--porcelain", "--", "tracked", "untracked"]
        ),
        " M tracked\n?? untracked\n"
    );
}

fn saved(root: &Path, file: &str) -> Value {
    serde_json::from_str(&read(root, file)).unwrap_or_default()
}

fn mark(root: &Path) -> Value {
    saved(root, PLACEMENTS)["agents"][read(root, "agent")]["turn"].clone()
}

fn assigned(root: &Path) -> bool {
    let inbox = saved(root, INBOX);
    inbox["owed"][0]["id"] == ASSIGNMENT
        && inbox["owed"][0]["taken"] == true
        && inbox["owed"][0]["agent"] == read(root, "agent")
}

fn finished(root: &Path) -> bool {
    let inbox = saved(root, INBOX);
    inbox["owed"] == json!([])
        && inbox["threads"]["reports"]
            .as_array()
            .is_some_and(|reports| {
                reports.iter().any(|r| {
                    r[0] == read(root, "agent")
                        && r[1] == true
                        && r[2].as_str().is_some_and(|s| s.contains("restart-result"))
                })
            })
}

#[test]
fn recovers_one_assignment_after_desktop_restart() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    dirty(&root.join("project"));
    dirty(&root.join("ws"));
    fs::write(root.join("credential"), "valid").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let node = runtime.block_on(node::serve(&root));
    restart(&root, &node);
    let prompts = node.prompts(&root);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains(ASSIGNMENT));
    check_dirty(&root.join("project"));
    check_dirty(&root.join("ws"));
}

fn restart(root: &Path, node: &node::Node) {
    let base = &node.base;
    let mut first = Desktop::launch(root, base, "first");
    first.until(root, "accepted assignment", || {
        assigned(root)
            && !node.prompts(root).is_empty()
            && mark(root)["run_id"].is_string()
            && read(root, "requests").contains("GET /stream/")
    });
    drop(first);
    let turn = mark(root);
    let run = turn["run_id"].as_str().unwrap();
    assert!(read(root, "requests").contains(&format!("GET /stream/{run}")));
    fs::write(root.join("stopped"), "").unwrap();
    fs::write(root.join("credential"), "expired").unwrap();
    fs::write(root.join("offline"), "").unwrap();
    let mut second = Desktop::launch(root, base, "reopened");
    second.until(root, "credential rejection", || {
        read(root, "fleet").contains("expired")
    });
    fs::write(root.join("credential"), "valid").unwrap();
    second.until(root, "inventory timeout", || {
        read(root, "fleet").contains("unavailable")
    });
    assert!(assigned(root));
    assert_eq!(mark(root), turn);
    assert!(root.join("stopped").exists());
    let before = read(root, "requests");
    fs::remove_file(root.join("offline")).unwrap();
    second.until(root, "wake and reattach", || {
        let requests = read(root, "requests");
        let Some(follow) = requests.strip_prefix(&before) else {
            return false;
        };
        follow.contains(&format!("GET /v1/run/{run}/status"))
            && follow.contains(&format!("GET /stream/{run}?"))
    });
    assert!(!root.join("stopped").exists());
    assert!(assigned(root));
    node.release.notify_one();
    second.until(root, "automatic settlement", || {
        finished(root) && mark(root).is_null()
    });
    drop(second);
    verify_submission(root, run);
}

fn verify_submission(root: &Path, run: &str) {
    let requests = read(root, "requests");
    let fleet = read(root, "fleet");
    eprintln!("assignment={ASSIGNMENT} run={run}\n{fleet}{requests}");
    assert!(fleet.contains("stopped") && fleet.contains("wake"));

    assert_eq!(
        requests
            .lines()
            .filter(|line| line.starts_with("POST "))
            .count(),
        1
    );
}
