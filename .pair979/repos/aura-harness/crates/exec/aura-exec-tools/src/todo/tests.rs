use super::*;
use serde_json::json;

fn item(id: &str, content: &str, status: TodoStatus) -> TodoItem {
    TodoItem {
        id: id.into(),
        content: content.into(),
        status,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

fn ids<'a>(items: impl Iterator<Item = &'a TodoItem>) -> Vec<&'a str> {
    items.map(|item| item.id.as_str()).collect()
}

#[test]
fn an_item_waits_on_the_user_until_cleared_closed_or_handed_out() {
    let current = vec![
        item("1", "deploy", TodoStatus::Pending),
        item("2", "docs", TodoStatus::Pending),
    ];
    let mark = json!({"merge": true, "todos": [{"id": "1", "needs_user": " sign in to Render "}]});
    let waiting = apply_todo_write(&current, &mark).unwrap();
    assert_eq!(waiting[0].needs_user.as_deref(), Some("sign in to Render"));
    assert!(waiting[0].waits_on_user() && !waiting[1].waits_on_user());
    assert_eq!(ids(startable(&waiting)), ["2"]);
    assert!(
        render_todos(&waiting).contains("[ ] deploy (id: 1, needs the user: sign in to Render)")
    );

    let clear = json!({"merge": true, "todos": [{"id": "1", "needs_user": ""}]});
    assert_eq!(
        apply_todo_write(&waiting, &clear).unwrap()[0].needs_user,
        None
    );
    let close = json!({"merge": true, "todos": [{"id": "1", "status": "completed"}]});
    assert_eq!(
        apply_todo_write(&waiting, &close).unwrap()[0].needs_user,
        None
    );
    let handed_out = json!({"to": "REN4", "todo_id": "1"});
    let assigned = assign_task(&waiting, ASSIGN_TOOL_NAME, &handed_out).unwrap();
    assert_eq!(assigned[0].needs_user, None);
    let born_closed =
        json!({"todos": [{"id": "1", "content": "x", "status": "cancelled", "needs_user": "pay"}]});
    assert_eq!(
        apply_todo_write(&[], &born_closed).unwrap()[0].needs_user,
        None
    );

    let saved = serde_json::to_value(&current[0]).unwrap();
    assert!(saved.get("needs_user").is_none(), "{saved}");
    assert!(saved.get("after").is_none(), "{saved}");
    let old: TodoItem =
        serde_json::from_value(json!({"id": "1", "content": "a", "status": "pending"})).unwrap();
    assert_eq!(old, item("1", "a", TodoStatus::Pending));
}

#[test]
fn an_item_after_another_waits_while_that_one_is_open() {
    let list = json!({"todos": [
        {"id": "plan", "content": "write the plan", "status": "in_progress"},
        {"id": "build", "content": "build it", "after": " plan "},
        {"id": "icons", "content": "adopt the icons"},
        {"id": "self", "content": "odd", "after": "self"},
        {"id": "gone", "content": "after nothing listed", "after": "nope"}
    ]});
    let todos = apply_todo_write(&[], &list).unwrap();
    assert_eq!(todos[1].after.as_deref(), Some("plan"));
    assert_eq!(
        waits_for(&todos, &todos[1]).map(|first| first.id.as_str()),
        Some("plan")
    );
    assert_eq!(ids(startable(&todos)), ["plan", "icons", "self", "gone"]);
    assert!(render_todos(&todos).contains("[ ] build it (id: build, after: plan)"));

    let planned = json!({"merge": true, "todos": [{"id": "plan", "status": "completed"}]});
    let next = apply_todo_write(&todos, &planned).unwrap();
    assert_eq!(ids(startable(&next)), ["build", "icons", "self", "gone"]);
    assert!(render_todos(&next).contains("[ ] build it (id: build)"));

    let cleared = json!({"merge": true, "todos": [{"id": "build", "after": ""}]});
    assert_eq!(apply_todo_write(&todos, &cleared).unwrap()[1].after, None);
}

#[test]
fn an_item_waits_while_one_in_progress_changes_the_same_paths() {
    let list = json!({"todos": [
        {"id": "server", "content": "server routes", "status": "in_progress",
         "paths": ["crates/server/**"]},
        {"id": "auth", "content": "auth in the server", "paths": [" crates/server/src/auth.rs ", ""]},
        {"id": "db", "content": "the db crate", "paths": ["crates/db"]},
        {"id": "docs", "content": "docs"}
    ]});
    let todos = apply_todo_write(&[], &list).unwrap();
    assert_eq!(todos[1].paths, ["crates/server/src/auth.rs"]);
    assert_eq!(
        sharing_paths(&todos, &todos[1]).map(|busy| busy.id.as_str()),
        Some("server")
    );
    assert_eq!(sharing_paths(&todos, &todos[0]), None, "already under way");
    assert_eq!(ids(startable(&todos)), ["server", "db", "docs"]);
    assert!(render_todos(&todos).contains("(id: auth, shares paths with: server)"));

    let landed = json!({"merge": true, "todos": [{"id": "server", "status": "completed"}]});
    let next = apply_todo_write(&todos, &landed).unwrap();
    assert_eq!(ids(startable(&next)), ["auth", "db", "docs"]);

    let cleared = json!({"merge": true, "todos": [{"id": "auth", "paths": []}]});
    assert!(apply_todo_write(&todos, &cleared).unwrap()[1]
        .paths
        .is_empty());
    let saved = serde_json::to_value(&todos[3]).unwrap();
    assert!(saved.get("paths").is_none(), "{saved}");
}

#[test]
fn paths_overlap_when_one_holds_the_other() {
    for (a, b) in [
        ("crates/server/**", "crates/server/src/main.rs"),
        ("crates/server", "crates/server"),
        ("./crates/server/", "crates/server/src/*.rs"),
        ("*.md", "crates/db/README.md"),
        ("crates/server/src/*.rs", "crates/server/src/lib.rs"),
    ] {
        assert!(paths_overlap(a, b), "{a} and {b}");
        assert!(paths_overlap(b, a), "{b} and {a}");
    }
    for (a, b) in [
        ("crates/server/src/*.rs", "crates/server/Cargo.toml"),
        ("crates/server/**", "crates/serverless/src/lib.rs"),
        ("crates/server", "crates/db"),
        ("src/app.rs", "src/app.rs.bak"),
    ] {
        assert!(!paths_overlap(a, b), "{a} and {b}");
    }
}

#[test]
fn a_task_assigns_its_todo_and_the_report_closes_it() {
    let current = vec![
        item("1", "read", TodoStatus::Pending),
        item("2", "edit", TodoStatus::Pending),
    ];
    let args = json!({"subagent_type": "explorer", "prompt": "p", "todo_id": "1"});
    assert_eq!(task_todo("task", &args), Some(("1", true)));
    assert_eq!(task_todo("read_file", &args), None);
    let assigned = assign_task(&current, "task", &args).unwrap();
    assert_eq!(assigned[0].status, TodoStatus::InProgress);
    assert_eq!(assigned[0].assignee.as_deref(), Some("explorer"));

    let done = report_task(&assigned, "1", true, Some(&[])).unwrap();
    assert_eq!(done[0].status, TodoStatus::Completed);
    assert!(
        report_task(&done, "1", false, Some(&[])).is_none(),
        "a closed todo stays closed"
    );
    let failed = report_task(&assigned, "1", false, Some(&[])).unwrap();
    assert_eq!(failed[0].status, TodoStatus::Pending);
    assert_eq!(failed[0].assignee.as_deref(), Some("explorer"));

    let unlisted = json!({"subagent_type": "x", "todo_id": "9"});
    assert!(assign_task(&current, "task", &unlisted).is_none());
    assert!(assign_task(&current, "task", &json!({"subagent_type": "x"})).is_none());
}

#[test]
fn an_assignment_gives_its_todo_to_the_agent_and_reports_later() {
    let current = vec![item("1", "fix the parser", TodoStatus::Pending)];
    let to_member = json!({"to": "REN4", "prompt": "p", "todo_id": "1"});
    assert_eq!(task_todo(ASSIGN_TOOL_NAME, &to_member), Some(("1", false)));
    let assigned = assign_task(&current, ASSIGN_TOOL_NAME, &to_member).unwrap();
    assert_eq!(assigned[0].status, TodoStatus::InProgress);
    assert_eq!(assigned[0].assignee.as_deref(), Some("REN4"));

    let to_new = json!({"agent": "rust-engineer", "to": " ", "todo_id": "1"});
    let assigned = assign_task(&current, ASSIGN_TOOL_NAME, &to_new).unwrap();
    assert_eq!(assigned[0].assignee.as_deref(), Some("rust-engineer"));
}

#[test]
fn a_detached_task_reports_in_a_line_of_its_notice() {
    let args = json!({"subagent_type": "tests", "todo_id": "t", "spawn_mode": "detached"});
    assert_eq!(task_todo("task", &args), Some(("t", false)));
    let text = format!(
        "tests finished.\n{}\n{}",
        task_report_line("t", true, Some(&[])),
        task_report_line("u", false, Some(&[]))
    );
    let reports: Vec<(String, bool)> = task_reports(&text)
        .into_iter()
        .map(|report| (report.id, report.ok))
        .collect();
    assert_eq!(reports, [("t".to_string(), true), ("u".to_string(), false)]);
    assert!(task_reports("no report here").is_empty());
}

#[test]
fn replacing_the_list_keeps_assignees_of_kept_ids() {
    let mut current = vec![item("1", "a", TodoStatus::InProgress)];
    current[0].assignee = Some("implement".into());
    let next = apply_todo_write(
        &current,
        &json!({"todos": [{"id": "1", "content": "a2"}, {"id": "2", "content": "b"}]}),
    )
    .unwrap();
    assert_eq!(next[0].assignee.as_deref(), Some("implement"));
    assert_eq!(next[1].assignee, None);
    assert!(render_todos(&next).contains("(id: 1, agent: implement)"));
}

#[test]
fn replace_sets_whole_list() {
    let current = vec![item("old", "old", TodoStatus::Pending)];
    let next = apply_todo_write(
        &current,
        &json!({"todos": [{"id": "1", "content": "a"}, {"id": "2", "content": "b", "status": "in_progress"}]}),
    )
    .unwrap();
    assert_eq!(
        next,
        vec![
            item("1", "a", TodoStatus::Pending),
            item("2", "b", TodoStatus::InProgress)
        ]
    );
}

#[test]
fn merge_updates_by_id_and_appends() {
    let current = vec![
        item("1", "a", TodoStatus::InProgress),
        item("2", "b", TodoStatus::Pending),
    ];
    let next = apply_todo_write(
        &current,
        &json!({"merge": true, "todos": [{"id": "1", "status": "completed"}, {"id": "3", "content": "c"}]}),
    )
    .unwrap();
    assert_eq!(
        next,
        vec![
            item("1", "a", TodoStatus::Completed),
            item("2", "b", TodoStatus::Pending),
            item("3", "c", TodoStatus::Pending)
        ]
    );
    assert!(has_open_todos(&next));
}

#[test]
fn new_item_without_content_is_rejected() {
    let err = apply_todo_write(&[], &json!({"todos": [{"id": "1"}]})).unwrap_err();
    assert!(err.contains("needs content"));
}

#[test]
fn render_marks_status() {
    let text = render_todos(&[
        item("1", "a", TodoStatus::Completed),
        item("2", "b", TodoStatus::InProgress),
    ]);
    assert_eq!(text, "[x] a (id: 1)\n[~] b (id: 2)\n");
}
