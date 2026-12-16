//! Offline task migration and the follower, using the same checkout and store.
use super::{git, read, world, write, World};
use crate::event_loop::tasks::{
    load_all, writable_task_record_dir, PlanTasks, TaskRecord, TASKS_DIR,
};
use crate::local_git::{sync, SyncKind};
use crate::task_repair::migrate_task;
use std::fs;

const ID: &str = "fixture";
const FILE: &str = ".aura/tasks/fixture.json";
const SIBLING: &str = ".aura/tasks/other.json";
const PLAN: &str = ".aura/plans/example.plan.md";

fn record(id: &str, todo: &str) -> String {
    let mut r = TaskRecord::default();
    r.view.id = id.into();
    r.view.plan = Some(PLAN.into());
    r.view.plan_todo = Some(todo.into());
    format!("{}\n", serde_json::to_string_pretty(&r).unwrap())
}

async fn setup(tracked: bool) -> World {
    let w = world();
    fs::create_dir_all(w.seed.join(TASKS_DIR)).unwrap();
    w.land(SIBLING, &record("other", "sibling"));
    if tracked {
        w.land(FILE, &record(ID, "base"));
    }
    assert_eq!(sync(&w.repo()).await.unwrap().state.kind, SyncKind::InSync);
    let store = writable_task_record_dir(&w.clone).unwrap();
    assert!(store.is_absolute() && !store.starts_with(w.clone.canonicalize().unwrap()));
    w
}

fn index(w: &World) -> String {
    git(&w.clone, &["ls-files", "--stage"])
}

async fn blocked(w: &World, path: &str) {
    let before = w.tip("main");
    let entries = index(w);
    let result = sync(&w.repo()).await.unwrap();
    assert_eq!(result.state.kind, SyncKind::Blocked, "{:?}", result.state);
    assert!(result.state.reason.unwrap().contains(path));
    assert!(result.moved.is_none() && result.recovered.is_none());
    assert_eq!(w.tip("main"), before);
    assert_eq!(index(w), entries);
}

fn repair(w: &World, tracked: bool) {
    let before = w.tip("main");
    let entries = index(w);
    let local = record(ID, "local");
    let preview = migrate_task(&w.clone, ID, false).unwrap();
    assert_eq!(preview.tracked, tracked);
    assert!(!preview.active.exists() && !preview.archive.exists());
    assert_eq!(read(&w.clone, FILE), local);
    let result = migrate_task(&w.clone, ID, true).unwrap();
    assert_eq!(result, preview);
    assert_eq!(
        result.active.parent().unwrap(),
        writable_task_record_dir(&w.clone).unwrap()
    );
    for path in [&result.active, &result.archive] {
        assert_eq!(fs::read(path).unwrap(), local.as_bytes());
    }
    if tracked {
        assert_eq!(read(&w.clone, FILE), record(ID, "base"));
    } else {
        assert!(!w.clone.join(FILE).exists());
    }
    assert_eq!(index(w), entries);
    assert_eq!(w.tip("main"), before);
}

async fn followed(w: &World, landed: &str) {
    let result = sync(&w.repo()).await.unwrap();
    assert_eq!(result.state.kind, SyncKind::InSync, "{:?}", result.state);
    assert_eq!(w.tip("main"), landed);
    assert_eq!(read(&w.clone, FILE), record(ID, "incoming"));
    assert_eq!(w.tip(&format!(":{FILE}")), w.tip(&format!("HEAD:{FILE}")));
    let rows = load_all(&w.clone);
    assert_eq!(rows.len(), 2);
    let plans = PlanTasks::load(&w.clone);
    assert_eq!(plans.task(PLAN, "local"), Some(ID));
    assert_eq!(plans.task(PLAN, "incoming"), None);
}

#[tokio::test]
async fn tracked_repair_then_ff_preserves_sibling_and_partial_stage() {
    let w = setup(true).await;
    let landed = w.land(FILE, &record(ID, "incoming"));
    write(&w.clone, FILE, &record(ID, "local"));
    write(&w.clone, SIBLING, &record("other", "dirty sibling"));
    git(&w.clone, &["config", "merge.autoStash", "true"]);
    write(&w.clone, "a.txt", "staged\n");
    git(&w.clone, &["add", "a.txt"]);
    let staged = w.tip(":a.txt");
    write(&w.clone, "a.txt", "unstaged\n");
    blocked(&w, FILE).await;
    repair(&w, true);
    followed(&w, &landed).await;
    assert_eq!(w.tip(":a.txt"), staged);
    assert_eq!(read(&w.clone, "a.txt"), "unstaged\n");
    assert_eq!(read(&w.clone, SIBLING), record("other", "dirty sibling"));
    assert_eq!(
        w.tip(&format!(":{SIBLING}")),
        w.tip(&format!("HEAD:{SIBLING}"))
    );
}

#[tokio::test]
async fn ignored_untracked_record_blocks_addition_until_repaired() {
    let w = setup(false).await;
    write(&w.clone, ".git/info/exclude", ".aura/tasks/\n");
    write(&w.clone, FILE, &record(ID, "local"));
    git(&w.clone, &["check-ignore", FILE]);
    let landed = w.land(FILE, &record(ID, "incoming"));
    blocked(&w, FILE).await;
    repair(&w, false);
    followed(&w, &landed).await;
}

#[test]
fn nested_workspace_repair_preserves_current_record() {
    let w = world();
    let workspace = w.clone.join("project");
    fs::create_dir_all(workspace.join(TASKS_DIR)).unwrap();
    let base = record(ID, "base");
    w.commit_locally(&format!("project/{FILE}"), &base);
    let entries = index(&w);
    let original = format!(" \n{}", record(ID, "legacy"));
    write(&workspace, FILE, &original);
    let preview = migrate_task(&workspace, ID, false).unwrap();
    fs::create_dir_all(preview.active.parent().unwrap()).unwrap();
    for invalid in [String::from("{"), record("wrong", "current")] {
        fs::write(&preview.active, &invalid).unwrap();
        assert!(migrate_task(&workspace, ID, true).is_err());
        assert!(!preview.archive.exists());
        assert_eq!(read(&workspace, FILE), original);
        assert_eq!(fs::read_to_string(&preview.active).unwrap(), invalid);
    }
    let current = record(ID, "current");
    fs::write(&preview.active, &current).unwrap();
    assert_eq!(migrate_task(&workspace, ID, false).unwrap(), preview);
    assert!(!preview.archive.exists());
    assert_eq!(migrate_task(&workspace, ID, true).unwrap(), preview);
    assert_eq!(fs::read(preview.archive).unwrap(), original.as_bytes());
    assert_eq!(fs::read(preview.active).unwrap(), current.as_bytes());
    assert_eq!(read(&workspace, FILE), base);
    assert_eq!(index(&w), entries);
}

#[tokio::test]
async fn staged_task_is_not_repaired_and_real_file_clash_still_blocks() {
    let w = setup(true).await;
    let before = w.tip("main");
    w.land(FILE, &record(ID, "incoming"));
    w.land("a.txt", "incoming\n");
    write(&w.clone, "a.txt", "mine\n");
    write(&w.clone, FILE, &record(ID, "staged"));
    git(&w.clone, &["add", FILE]);
    write(&w.clone, FILE, &record(ID, "local"));
    let entries = index(&w);
    for apply in [false, true] {
        assert!(migrate_task(&w.clone, ID, apply).is_err());
    }
    assert_eq!(index(&w), entries);
    assert_eq!(read(&w.clone, FILE), record(ID, "local"));
    assert_eq!(w.tip("main"), before);
    assert!(!writable_task_record_dir(&w.clone).unwrap().exists());
    blocked(&w, FILE).await;
    git(&w.clone, &["restore", "--staged", FILE]);
    repair(&w, true);
    blocked(&w, "a.txt").await;
    assert_eq!(read(&w.clone, "a.txt"), "mine\n");
}

#[tokio::test]
async fn repaired_divergence_waits_for_unrelated_stage_then_recovers_local_tip() {
    let w = setup(true).await;
    let mine = w.commit_locally("mine.txt", "my commit\n");
    let landed = w.land(FILE, &record(ID, "incoming"));
    write(&w.clone, FILE, &record(ID, "local"));
    blocked(&w, FILE).await;
    write(&w.clone, "a.txt", "my stage\n");
    git(&w.clone, &["add", "a.txt"]);
    repair(&w, true);
    let branches = git(&w.clone, &["show-ref", "--heads"]);
    blocked(&w, "unstage").await;
    assert_eq!(git(&w.clone, &["show-ref", "--heads"]), branches);
    assert_eq!(read(&w.clone, "a.txt"), "my stage\n");
    git(&w.clone, &["restore", "--staged", "a.txt"]);
    followed(&w, &landed).await;
    assert_eq!(w.tip(&format!("aura/recovered-main-{}", &mine[..8])), mine);
    assert_eq!(read(&w.clone, "a.txt"), "my stage\n");
}
