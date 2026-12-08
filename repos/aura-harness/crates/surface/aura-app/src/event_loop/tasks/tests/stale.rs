//! The startup cleanup: stale tasks are done only when their items are
//! proved, by an inbox report (one that shipped code included) or a
//! landed queue entry, and closed else.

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
            pushed: Some(vec![branch.to_string()]),
        }),
        ..item(content, TodoState::Completed)
    }
}

fn saved(dir: &Path, records: &[TaskRecord]) {
    for record in records {
        save_in(&dir.join(TASKS_DIR), record).unwrap();
    }
}

fn kept(dir: &Path, id: &str) -> TaskView {
    load_all(dir)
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
    let completed = |id, at, items| record(id, at, TaskState::Completed, items);
    let mut handed = running("handed", 2, vec![done_item("lex")]);
    handed.view.parent = Some("left".to_string());
    let pending = |text| vec![item(text, TodoState::Pending)];
    let marked = |text| item(text, TodoState::Completed);
    saved(
        dir,
        &[
            open(
                "newest",
                9,
                vec![marked("asked"), item("next", TodoState::Pending)],
            ),
            open("landed", 8, vec![shipped("fix", "aura/fix-rus1")]),
            open("unlanded", 7, vec![shipped("ui", "aura/ui-rus1")]),
            open(
                "marked",
                6,
                vec![marked("look"), item("rest", TodoState::Pending)],
            ),
            completed("answered", 5, vec![marked("reply")]),
            completed(
                "wrongly",
                4,
                vec![marked("a"), item("b", TodoState::Cancelled)],
            ),
            completed("empty", 3, vec![]),
            handed,
            running(
                "left",
                1,
                vec![marked("cut"), item("half", TodoState::Pending)],
            ),
            running("live", 0, pending("now")),
        ],
    );
}

#[test]
fn the_startup_cleanup_marks_done_only_what_it_can_verify() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().to_path_buf();
    save_leftovers(&dir);
    let landed = Landed::of([("aura/fix-rus1".to_string(), "abc123".to_string())]);
    let mut records = load_all(&dir);
    let live = HashSet::from(["live"]);

    let cleanup = clean_up(&dir, &mut records, &live, &landed, 99);

    assert_eq!(cleanup, Cleanup { done: 2, closed: 6 });
    assert_states(&dir);
    assert_eq!(kept(&dir, "handed").completed_ms, None, "inferred finish");
    assert_eq!(kept(&dir, "answered").completed_ms, None, "legacy finish");
    assert_items(&dir);
}

/// The states [`save_leftovers`]' tasks end in.
fn assert_states(dir: &Path) {
    let expected = [
        (
            "newest",
            TaskState::Open,
            "the newest request is no leftover",
        ),
        (
            "landed",
            TaskState::Closed,
            "superseded: closed, never done",
        ),
        ("unlanded", TaskState::Closed, "superseded"),
        ("marked", TaskState::Closed, "superseded"),
        (
            "answered",
            TaskState::Completed,
            "marked in a turn that ended well",
        ),
        (
            "wrongly",
            TaskState::Closed,
            "an item was dropped: not all done",
        ),
        ("empty", TaskState::Closed, "nothing to show it done"),
        ("handed", TaskState::Completed, "its member's ok report"),
        ("left", TaskState::Closed, "its turn was cut off"),
        ("live", TaskState::Running, "worked on now"),
    ];
    for (id, wanted, why) in expected {
        assert_eq!(kept(dir, id).state, wanted, "{id}: {why}");
    }
}

/// What [`save_leftovers`]' items end as.
fn assert_items(dir: &Path) {
    let view = |id: &str| kept(dir, id);
    let is_done = |id: &str, at: usize| view(id).items[at].is_done();
    assert_eq!(
        view("landed").items[0].proof,
        Some(TodoProof::Landed {
            merge: "abc123".into()
        }),
        "its push landed: the item is done"
    );
    assert!(
        is_done("unlanded", 0),
        "shipped: done on its push, landed or not"
    );
    assert!(is_done("newest", 0) && is_done("marked", 0) && is_done("answered", 0));
    assert_eq!(view("marked").items[1].state, TodoState::Closed);
    assert!(!is_done("left", 0), "marked in a turn cut off");
    assert_eq!(view("left").items[1].state, TodoState::Closed);
    assert_eq!(view("wrongly").items[1].state, TodoState::Cancelled);
}

#[test]
fn a_stale_item_proved_in_the_newest_list_is_done_but_its_request_closed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().to_path_buf();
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
    let mut records = load_all(&dir);
    let cleanup = clean_up(&dir, &mut records, &HashSet::new(), &Landed::default(), 9);
    assert_eq!(cleanup, Cleanup { done: 0, closed: 1 });
    assert_eq!(kept(&dir, "old").state, TaskState::Closed);
    assert!(kept(&dir, "old").items[0].is_done());
}

#[tokio::test]
async fn the_cleanup_runs_once_per_workspace_and_run() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().to_path_buf();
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
