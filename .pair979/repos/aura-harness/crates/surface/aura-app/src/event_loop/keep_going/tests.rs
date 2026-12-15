use super::*;
use aura_exec_tools::todo::TodoStatus;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const NOW: u64 = 30 * DAY_MS;

fn todo(id: &str, content: &str) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: content.to_string(),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

/// The steps of `sweeps` sweeps that see `coordinator` free with unstarted
/// todos whose state is `marker`.
fn steps(desk: &KeepGoing, coordinator: AgentId, marker: u64, sweeps: usize) -> Vec<Step> {
    (0..sweeps)
        .map(|_| desk.seen(coordinator, marker, true, NOW))
        .collect()
}

#[test]
fn it_asks_on_every_third_quiet_sweep_twice_then_tells_once() {
    let desk = KeepGoing::default();
    let lead = AgentId::new([1; 32]);
    let mut expected = vec![Step::Wait, Step::Wait, Step::Ask];
    expected.extend([Step::Wait, Step::Wait, Step::Ask]);
    expected.extend([Step::Wait, Step::Wait, Step::Tell]);
    expected.extend([Step::Wait; 6]);
    assert_eq!(steps(&desk, lead, 7, 15), expected);

    // A change in its todos or the reports owed for them starts again.
    assert_eq!(
        steps(&desk, lead, 8, 3),
        [Step::Wait, Step::Wait, Step::Ask]
    );
}

#[test]
fn work_or_nothing_left_to_start_resets_the_count_but_not_the_asks() {
    let desk = KeepGoing::default();
    let lead = AgentId::new([1; 32]);
    assert_eq!(steps(&desk, lead, 7, 3)[2], Step::Ask);
    assert_eq!(steps(&desk, lead, 7, 2), [Step::Wait, Step::Wait]);
    desk.busy(lead, NOW);
    assert_eq!(steps(&desk, lead, 7, 2), [Step::Wait, Step::Wait]);
    assert_eq!(desk.seen(lead, 7, false, NOW), Step::Wait);
    assert_eq!(steps(&desk, lead, 7, 3)[2], Step::Ask, "its second ask");
    assert_eq!(steps(&desk, lead, 7, 3)[2], Step::Tell);
}

#[test]
fn a_coordinator_that_last_worked_over_a_day_ago_is_left_alone() {
    let desk = KeepGoing::default();
    let (old, recent) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    let saved = |updated_ms| SessionCheckpoint {
        updated_ms,
        ..SessionCheckpoint::new(0, 0, Vec::new(), vec![todo("1", "a")], Default::default())
    };
    desk.read(old, Some(saved(NOW - 2 * DAY_MS)), NOW);
    desk.read(recent, Some(saved(NOW - DAY_MS / 2)), NOW);
    assert_eq!(desk.watch(old).unwrap().saved.unwrap().len(), 1);
    assert_eq!(steps(&desk, old, 7, 6), [Step::Wait; 6]);
    assert_eq!(steps(&desk, recent, 7, 3)[2], Step::Ask);

    // Once it works again it is no longer set aside.
    desk.busy(old, NOW);
    assert!(desk.watch(old).unwrap().saved.is_none(), "read again");
    assert_eq!(steps(&desk, old, 7, 3)[2], Step::Ask);
}

#[test]
fn the_marker_follows_open_todos_and_owed_reports() {
    let mut todos = vec![todo("1", "a"), todo("2", "b")];
    let owed = HashMap::new();
    let first = words::marker(&todos, &owed);
    assert_eq!(first, words::marker(&todos, &owed));

    todos[1].status = TodoStatus::Completed;
    let closed = words::marker(&todos, &owed);
    assert_ne!(first, closed);
    todos[1].content = "closed items don't count".to_string();
    assert_eq!(closed, words::marker(&todos, &owed));

    todos[0].needs_user = Some("sign in".to_string());
    assert_ne!(closed, words::marker(&todos, &owed));
    todos[0].needs_user = None;
    let handed = HashMap::from([("1".to_string(), AgentId::new([4; 32]))]);
    assert_ne!(closed, words::marker(&todos, &handed));
}

#[test]
fn the_words_list_the_todos_and_what_to_do() {
    let (wgpu, icons) = (
        todo("6", "Build the wgpu\nchat panel"),
        todo("7", "Adopt the icons"),
    );
    let ask = words::ask(&[&wgpu, &icons]);
    assert!(
        ask.contains("- [ ] 6: Build the wgpu chat panel\n- [ ] 7: Adopt the icons\n"),
        "{ask}"
    );
    for rule in [
        "side by side",
        "`todo_id`",
        "recommends",
        "`after`",
        "`needs_user`",
    ] {
        assert!(ask.contains(rule), "{rule}: {ask}");
    }
    assert_eq!(
        words::shown(2),
        "2 open todos had nobody on them, so the coordinator was asked to start them."
    );
    assert!(words::shown(1).starts_with("An open todo had nobody on it"));
    let post = words::post(&[&wgpu]);
    assert!(post.contains("asking the coordinator 2 times"), "{post}");
    assert!(
        post.contains("- [ ] 6: Build the wgpu chat panel\n"),
        "{post}"
    );
}
