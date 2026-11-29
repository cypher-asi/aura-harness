//! A request that ends well closes the ones the agent's earlier messages
//! left open, so the drawer shows no stale task: closed, not done, unless
//! every item is proved done.

use super::*;

/// A request of `lead` in `workspace`, asked with `text`, whose turn leaves
/// `items` and ends as their state says; or failed when `failed`.
async fn request(
    tasks: &TaskBoard,
    (lead, workspace): (AgentId, &Path),
    text: &str,
    items: Vec<(String, TodoView)>,
    failed: bool,
) {
    tasks.begin_request(lead, workspace.to_path_buf(), "Lead", text, None, false);
    tasks.touch(lead).await;
    tasks.set_items(lead, items).await;
    tasks
        .end_request(lead, |items| request_state(false, failed, items), None)
        .await;
}

fn states(workspace: &Path) -> Vec<(String, TaskState)> {
    let mut kept: Vec<(String, TaskState)> = load_all(workspace)
        .into_iter()
        .map(|record| (record.view.title, record.view.state))
        .collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    kept
}

#[tokio::test]
async fn a_request_that_ends_well_closes_the_ones_left_open_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let lead = agent(1);
    let at = (lead, dir.path());
    let open = || vec![todo("1", "look", TodoState::Pending)];
    request(&tasks, at, "first ask", open(), false).await;
    request(&tasks, at, "second ask", open(), false).await;
    assert_eq!(
        states(dir.path()),
        [
            ("first ask".to_string(), TaskState::Closed),
            ("second ask".to_string(), TaskState::Open),
        ],
        "only the newest request stays open; the older is closed, not done"
    );
    let done = || vec![todo("1", "done", TodoState::Completed)];
    request(&tasks, at, "third ask", done(), false).await;
    assert_eq!(
        states(dir.path()),
        [
            ("first ask".to_string(), TaskState::Closed),
            ("second ask".to_string(), TaskState::Closed),
            ("third ask".to_string(), TaskState::Completed),
        ],
        "the superseded are closed; the newest, marked done in a turn that ended well, is done"
    );
    let first = load_all(dir.path())
        .into_iter()
        .find(|record| record.view.title == "first ask")
        .unwrap();
    assert_eq!(
        first.view.items[0].state,
        TodoState::Closed,
        "closed, not cancelled: nobody dropped it"
    );
}

#[tokio::test]
async fn an_open_request_keeps_the_newest_open_and_closes_the_older() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let at = (agent(1), dir.path());
    let open = || vec![todo("1", "look", TodoState::Pending)];
    request(&tasks, at, "first ask", open(), false).await;
    // Ends with work left: open itself, but it supersedes the first.
    let half = vec![
        todo("1", "done", TodoState::Completed),
        todo("2", "next", TodoState::Pending),
    ];
    request(&tasks, at, "second ask", half, false).await;
    assert_eq!(
        states(dir.path()),
        [
            ("first ask".to_string(), TaskState::Closed),
            ("second ask".to_string(), TaskState::Open),
        ]
    );
}

#[tokio::test]
async fn a_superseded_request_is_closed_even_with_its_items_proved() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let at = (agent(1), dir.path());
    let assigned = vec![todo("1", "fix the parser", TodoState::InProgress)];
    request(&tasks, at, "first ask", assigned, false).await;
    // The member's ok report, with nothing pushed, proved it meanwhile.
    let proved = vec![("1".to_string(), done_item("fix the parser"))];
    request(&tasks, at, "second ask", proved, false).await;
    assert_eq!(
        states(dir.path()),
        [
            ("first ask".to_string(), TaskState::Closed),
            ("second ask".to_string(), TaskState::Completed),
        ]
    );
    let first = load_all(dir.path())
        .into_iter()
        .find(|record| record.view.title == "first ask")
        .unwrap();
    assert!(first.view.items[0].is_done(), "its item keeps the proof");
}

#[tokio::test]
async fn a_superseded_requests_dropped_item_stays_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let at = (agent(1), dir.path());
    let items = vec![
        todo("1", "dropped", TodoState::Cancelled),
        todo("2", "left", TodoState::Pending),
    ];
    request(&tasks, at, "first ask", items, false).await;
    let next = vec![todo("3", "next", TodoState::Pending)];
    request(&tasks, at, "second ask", next, false).await;
    let first = load_all(dir.path())
        .into_iter()
        .find(|record| record.view.title == "first ask")
        .unwrap();
    let states: Vec<TodoState> = first.view.items.iter().map(|i| i.state).collect();
    assert_eq!(states, [TodoState::Cancelled, TodoState::Closed]);
    assert_eq!(first.view.state, TaskState::Closed);
}

#[tokio::test]
async fn a_failed_request_and_other_agents_tasks_close_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let (lead, other) = (agent(1), agent(2));
    let open = || vec![todo("1", "look", TodoState::Pending)];
    request(&tasks, (lead, dir.path()), "lead ask", open(), false).await;
    request(&tasks, (other, dir.path()), "other ask", open(), false).await;
    request(&tasks, (lead, dir.path()), "broke", open(), true).await;
    let kept = states(dir.path());
    assert!(
        kept.contains(&("lead ask".to_string(), TaskState::Open)),
        "{kept:?}"
    );
    let done = || vec![todo("1", "done", TodoState::Completed)];
    request(&tasks, (lead, dir.path()), "fine", done(), false).await;
    let kept = states(dir.path());
    assert!(
        kept.contains(&("lead ask".to_string(), TaskState::Closed)),
        "{kept:?}"
    );
    assert!(
        kept.contains(&("other ask".to_string(), TaskState::Open)),
        "another agent's: {kept:?}"
    );
}

#[tokio::test]
async fn a_handed_task_is_left_to_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let (tasks, _rx, _) = board();
    let (lead, coder) = (agent(1), agent(2));
    tasks.begin_request(lead, dir.path().to_path_buf(), "Lead", "plan", None, false);
    tasks.touch(lead).await;
    tasks.set_items(lead, two_todos()).await;
    tasks
        .begin_spawn(spawn_of(lead, coder, dir.path(), Some("a")))
        .await;
    // The coder's own later request ends well while its handed task is open.
    let done = || vec![todo("1", "done", TodoState::Completed)];
    request(&tasks, (coder, dir.path()), "coder ask", done(), false).await;
    let handed = load_all(dir.path())
        .into_iter()
        .find(|record| record.view.parent.is_some())
        .expect("the handed task");
    assert_ne!(
        handed.view.state,
        TaskState::Completed,
        "settles with its parent"
    );
}
