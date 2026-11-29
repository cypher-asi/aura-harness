//! The startup cleanup: stale tasks are done only when their items are
//! proved, by an inbox report or a landed queue entry, and closed else.

use super::super::stale::{clean_up, Cleanup};
use super::*;
use aura_ui::events::TodoProof;

fn record(id: &str, created_ms: u64, state: TaskState, items: Vec<TodoView>) -> TaskRecord {
    TaskRecord {
        view: TaskView {
            id: id.to_string(),
            title: id.to_string(),
            state,
            agent_id: "lead".to_string(),
            items,
            ..TaskView::default()
        },
        created_ms,
        tool_use_id: None,
    }
}

/// An item its member reported done having pushed `branch`.
fn shipped(content: &str, branch: &str) -> TodoView {
    TodoView {
        proof: Some(TodoProof::Reported {
            pushed: vec![branch.to_string()],
        }),
        ..item(content, TodoState::Completed)
    }
}

fn saved(dir: &Path, records: &[TaskRecord]) {
    for record in records {
        save_in(dir, record).unwrap();
    }
}

fn kept(dir: &Path, id: &str) -> TaskView {
    load_from(dir)
        .into_iter()
        .find(|record| record.view.id == id)
        .unwrap()
        .view
}

/// Tasks of one agent, newest first, of every kind the cleanup tells
/// apart, saved in `dir`.
fn save_leftovers(dir: &Path) {
    let open = |id, at, items| record(id, at, TaskState::Open, items);
    let running = |id, at, items| record(id, at, TaskState::Running, items);
    let mut handed = running("handed", 2, vec![done_item("lex")]);
    handed.view.parent = Some("left".to_string());
    let pending = |text| vec![item(text, TodoState::Pending)];
    saved(
        dir,
        &[
            open("newest", 6, pending("next")),
            open("landed", 5, vec![shipped("fix", "aura/fix-rus1")]),
            open("unlanded", 4, vec![shipped("ui", "aura/ui-rus1")]),
            open("marked", 3, vec![item("look", TodoState::Completed)]),
            handed,
            running("left", 1, pending("half")),
            running("live", 0, pending("now")),
        ],
    );
}

#[test]
fn the_startup_cleanup_marks_done_only_what_it_can_verify() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(TASKS_DIR);
    save_leftovers(&dir);
    let landed = Landed::of([("aura/fix-rus1".to_string(), "abc123".to_string())]);
    let mut records = load_from(&dir);
    let live = HashSet::from(["live"]);

    let cleanup = clean_up(&dir, &mut records, &live, &landed, 9);

    assert_eq!(cleanup, Cleanup { done: 2, closed: 3 });
    let state = |id: &str| kept(&dir, id).state;
    let expected = [
        (
            "newest",
            TaskState::Open,
            "the newest request is no leftover",
        ),
        ("landed", TaskState::Completed, "its push landed"),
        ("unlanded", TaskState::Closed, "its push never landed"),
        ("marked", TaskState::Closed, "marked done, no evidence"),
        ("handed", TaskState::Completed, "its member's ok report"),
        ("left", TaskState::Closed, "left running, its work unproved"),
        ("live", TaskState::Running, "worked on now"),
    ];
    for (id, wanted, why) in expected {
        assert_eq!(state(id), wanted, "{id}: {why}");
    }
    let landed_proof = TodoProof::Landed {
        merge: "abc123".into(),
    };
    assert_eq!(kept(&dir, "landed").items[0].proof, Some(landed_proof));
    assert_eq!(kept(&dir, "left").items[0].state, TodoState::Cancelled);
}

#[test]
fn a_stale_item_proved_in_the_newest_list_is_done() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(TASKS_DIR);
    saved(
        &dir,
        &[
            record("newest", 2, TaskState::Open, vec![done_item("fix")]),
            record(
                "old",
                1,
                TaskState::Open,
                vec![item("fix", TodoState::InProgress)],
            ),
        ],
    );
    let mut records = load_from(&dir);
    let cleanup = clean_up(&dir, &mut records, &HashSet::new(), &Landed::default(), 9);
    assert_eq!(cleanup, Cleanup { done: 1, closed: 0 });
    assert_eq!(kept(&dir, "old").state, TaskState::Completed);
    assert!(kept(&dir, "old").items[0].is_done());
}

#[tokio::test]
async fn the_cleanup_runs_once_per_workspace_and_run() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(TASKS_DIR);
    saved(
        &dir,
        &[
            record(
                "newest",
                2,
                TaskState::Open,
                vec![item("a", TodoState::Pending)],
            ),
            record(
                "old",
                1,
                TaskState::Open,
                vec![item("b", TodoState::Pending)],
            ),
        ],
    );
    let (tasks, _rx, _shown) = board();
    assert!(tasks.cleans_up(root.path()));
    tasks.send_all(agent(1), root.path()).await;
    assert!(!tasks.cleans_up(root.path()));
    assert_eq!(kept(&dir, "old").state, TaskState::Closed);
    assert_eq!(kept(&dir, "newest").state, TaskState::Open);
}
