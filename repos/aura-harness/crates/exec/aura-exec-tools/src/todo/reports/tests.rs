use super::*;

fn item(id: &str, status: TodoStatus) -> TodoItem {
    TodoItem {
        id: id.into(),
        content: id.into(),
        status,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

#[test]
fn a_todo_marked_completed_in_a_turn_that_ended_well_is_proved() {
    let unlanded = TodoItem {
        proof: Some(TodoProof::Shipped {
            branches: vec!["aura/a".into()],
        }),
        ..item("shipped", TodoStatus::Completed)
    };
    let mut todos = vec![
        item("answered", TodoStatus::Completed),
        item("open", TodoStatus::InProgress),
        item("dropped", TodoStatus::Cancelled),
        unlanded.clone(),
    ];
    assert!(prove_marked(&mut todos));
    assert_eq!(todos[0].proof, Some(TodoProof::Marked));
    assert_eq!(todos[1].proof, None);
    assert_eq!(todos[2].proof, None);
    assert_eq!(todos[3], unlanded, "keeps its proof");
    assert!(!prove_marked(&mut todos), "once");
}

#[test]
fn a_report_line_round_trips_with_its_pushes() {
    let pushed = vec!["aura/a-rus1".to_string(), "aura/b \"x\"".to_string()];
    let line = task_report_line("t\"1", true, Some(&pushed));
    assert_eq!(
        line,
        r#"<task_report todo_id="t1" ok="true" pushed="aura/a-rus1 aura/bx"/>"#
    );
    assert_eq!(
        task_reports(&line),
        [TaskReport {
            id: "t1".into(),
            ok: true,
            pushed: Some(vec!["aura/a-rus1".into(), "aura/bx".into()]),
        }]
    );
    let none = task_report_line("t2", true, Some(&[]));
    assert_eq!(none, r#"<task_report todo_id="t2" ok="true" pushed=""/>"#);
    assert_eq!(task_reports(&none)[0].pushed, Some(Vec::new()));
    let unread = task_report_line("t3", true, None);
    assert_eq!(unread, r#"<task_report todo_id="t3" ok="true"/>"#);
    assert_eq!(task_reports(&unread)[0].pushed, None);
}

#[test]
fn a_done_report_without_code_proves_its_todo() {
    let list = [item("1", TodoStatus::InProgress)];
    let done = report_task(&list, "1", true, Some(&[])).unwrap();
    assert_eq!(done[0].status, TodoStatus::Completed);
    assert!(done[0].proof.as_ref().is_some_and(TodoProof::is_verified));

    let failed = report_task(&list, "1", false, Some(&[])).unwrap();
    assert_eq!(failed[0].status, TodoStatus::Pending);
    assert_eq!(failed[0].proof, None);
}

#[test]
fn an_ok_report_whose_pushes_could_not_be_read_proves_nothing() {
    let list = [item("1", TodoStatus::InProgress)];
    let mut after = apply_reports(&list, &task_report_line("1", true, None)).unwrap();
    assert_eq!(after[0].status, TodoStatus::Completed);
    assert_eq!(after[0].proof, Some(TodoProof::Reported { pushed: None }));
    assert!(!after[0].proof.as_ref().is_some_and(TodoProof::is_verified));
    assert!(
        !prove_marked(&mut after),
        "its turn ending proves it no more"
    );
    let landed = apply_reports(&after, &queue_landed_line("aura/x", "m"));
    assert!(landed.is_none(), "no branch to land");
}

#[test]
fn a_todo_the_lead_closed_takes_a_later_reports_proof_only() {
    let closed = [item("1", TodoStatus::Completed)];
    let none = Some(&[][..]);
    let proved = report_task(&closed, "1", true, none).unwrap();
    assert!(proved[0].proof.is_some());
    assert!(report_task(&proved, "1", true, none).is_none());
    assert!(report_task(&closed, "1", false, none).is_none());
    assert!(report_task(&[item("2", TodoStatus::Cancelled)], "2", true, none).is_none());
}

#[test]
fn a_todo_whose_push_landed_is_proved_by_the_landing() {
    let list = [
        item("1", TodoStatus::InProgress),
        item("2", TodoStatus::Completed),
    ];
    let text = format!(
        "{}\nMerge queue: q1 landed\n{}",
        task_report_line("1", true, Some(&["aura/fix-rus1".into()])),
        queue_landed_line("aura/fix-rus1", "abc123")
    );
    let after = apply_reports(&list, &text).unwrap();
    assert_eq!(
        after[0].proof,
        Some(TodoProof::Landed {
            merge: "abc123".into()
        })
    );
    assert_eq!(after[1].proof, None, "closed by its lead: no evidence");
    assert!(apply_reports(&after, &queue_landed_line("aura/other", "f")).is_none());
    assert_eq!(
        queue_landings(&queue_landed_line("aura/x", "m")),
        [("aura/x".to_string(), "m".to_string())]
    );
}

#[test]
fn a_pushed_report_is_done_on_its_push() {
    let list = [item("1", TodoStatus::InProgress)];
    let line = task_report_line("1", true, Some(&["aura/fix-rus1".into()]));
    let after = apply_reports(&list, &line).unwrap();
    assert_eq!(after[0].status, TodoStatus::Completed);
    assert_eq!(
        after[0].proof,
        Some(TodoProof::Shipped {
            branches: vec!["aura/fix-rus1".into()]
        })
    );
    assert!(after[0].proof.as_ref().is_some_and(TodoProof::is_verified));
}

#[test]
fn a_real_failure_of_its_merge_reopens_a_shipped_todo() {
    let shipped = |id: &str, branch: &str| TodoItem {
        proof: Some(TodoProof::Shipped {
            branches: vec![branch.into()],
        }),
        ..item(id, TodoStatus::Completed)
    };
    let old = TodoItem {
        proof: Some(TodoProof::Reported {
            pushed: Some(vec!["aura/old-rus3".into()]),
        }),
        ..item("old", TodoStatus::Completed)
    };
    let list = [
        shipped("1", "aura/fix-rus1"),
        shipped("2", "aura/b-rus2"),
        old,
    ];
    let text = format!(
        "Merge queue: q830 failed: RUS1 aura/fix-rus1: test failed\n{}",
        queue_failed_line("aura/fix-rus1", "q830")
    );
    let after = apply_reports(&list, &text).unwrap();
    assert_eq!(after[0].status, TodoStatus::Pending, "reopened");
    assert_eq!(after[0].proof, None);
    assert_eq!(after[1], list[1], "another branch's todo stays done");
    let again = apply_reports(&after, &queue_failed_line("aura/old-rus3", "q9")).unwrap();
    assert_eq!(again[2].status, TodoStatus::Pending, "an old report too");
    assert!(
        apply_reports(&again, &text).is_none(),
        "told again: it is open already"
    );

    let landed = apply_reports(&list, &queue_landed_line("aura/fix-rus1", "m")).unwrap();
    assert!(
        apply_reports(&landed, &queue_failed_line("aura/fix-rus1", "q831")).is_none(),
        "landed: a later failure of the branch is another merge's"
    );
    assert_eq!(
        queue_failures(&queue_failed_line("aura/x\"", "q1")),
        [("aura/x".to_string(), "q1".to_string())]
    );
}

#[test]
fn a_cancel_line_cancels_its_open_todo_only() {
    let list = [
        item("plan", TodoStatus::InProgress),
        item("other", TodoStatus::Pending),
        item("done", TodoStatus::Completed),
    ];
    let line = task_cancelled_line("plan");
    assert_eq!(line, "<task_cancelled todo_id=\"plan\"/>");
    let text = format!("The user cancelled the plan.\n\n{line}");
    let after = apply_reports(&list, &text).unwrap();
    assert_eq!(after[0].status, TodoStatus::Cancelled);
    assert_eq!(after[1], list[1]);
    assert!(apply_reports(&after, &text).is_none(), "once");
    assert!(
        apply_reports(&list, &task_cancelled_line("done")).is_none(),
        "a closed todo stays as it is"
    );
    assert!(apply_reports(&list, &task_cancelled_line("")).is_none());
    assert_eq!(
        task_cancelled_line("a\"b"),
        "<task_cancelled todo_id=\"ab\"/>",
        "quotes can't end the id"
    );
}
