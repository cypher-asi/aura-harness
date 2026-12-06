use super::*;
use crate::workspace::WorkspaceView;

fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: None,
        proof: None,
        ready: false,
    }
}

fn member() -> AgentSummary {
    AgentSummary {
        id: "m1".into(),
        name: "rust-engineer #433".into(),
        code: Some("RUS433".into()),
        definition: Some("rust-engineer".into()),
        task: Some(MemberTaskView {
            title: "Member hover card".into(),
            description: "Hover a member's name".into(),
            done: false,
        }),
        ..AgentSummary::default()
    }
}

#[test]
fn a_member_at_work_shows_its_task_todos_and_queue() {
    let todos = [
        todo("Read", TodoState::Completed),
        todo("Draw", TodoState::InProgress),
        todo("Drop", TodoState::Cancelled),
        todo("Ship", TodoState::Pending),
    ];
    let card = MemberCard::new(&member(), &todos, 2);
    assert_eq!(card.code.as_deref(), Some("RUS433"));
    assert_eq!(card.who, "rust-engineer");
    assert_eq!(card.task.as_ref().unwrap().title, "Member hover card");
    assert_eq!(card.todos.len(), 4);
    assert_eq!(card.todos_heading(), "Todos · 1 of 3 done");
    assert_eq!(card.queued_text(), "2 messages queued");
}

#[test]
fn an_idle_member_has_empty_states() {
    let idle = AgentSummary {
        task: None,
        definition: None,
        code: None,
        ..member()
    };
    let card = MemberCard::new(&idle, &[], 0);
    assert_eq!(card.who, "rust-engineer #433");
    assert_eq!(card.task, None);
    assert_eq!(card.todos_heading(), NO_TODOS);
    assert_eq!(card.queued_text(), "Nothing queued");
    let blank = AgentSummary {
        task: Some(MemberTaskView::default()),
        ..member()
    };
    assert_eq!(MemberCard::new(&blank, &[], 0).task, None);
}

#[test]
fn a_subagent_shows_its_subtask_and_long_lists_are_cut() {
    let sub = AgentSummary {
        task: None,
        depth: 1,
        subtitle: Some("Fix parser escapes".into()),
        ..member()
    };
    let todos: Vec<_> = (0..11)
        .map(|n| todo(&format!("t{n}"), TodoState::Pending))
        .collect();
    let card = MemberCard::new(&sub, &todos, 1);
    let task = card.task.unwrap();
    assert_eq!(task.title, "Fix parser escapes");
    assert!(task.description.is_empty());
    assert_eq!(card.todos.len(), MAX_TODOS);
    assert_eq!(card.hidden_todos, 3);
    assert_eq!(queued_text(1), "1 message queued");

    let top = AgentSummary { depth: 0, ..sub };
    let card = MemberCard::new(&top, &[], 0);
    assert_eq!(
        card.task.map(|task| task.title),
        Some("Fix parser escapes".to_string()),
        "what its row shows, at any depth"
    );
    let untitled = AgentSummary {
        subtitle: None,
        ..top
    };
    assert_eq!(MemberCard::new(&untitled, &[], 0).task, None);
}

#[test]
fn a_finished_task_stays_marked_done_on_the_card_and_the_row() {
    let finished = AgentSummary {
        title: Some("Member hover card".into()),
        task: Some(MemberTaskView {
            done: true,
            ..member().task.unwrap()
        }),
        ..member()
    };
    let task = MemberCard::new(&finished, &[], 0).task.unwrap();
    assert!(task.done);
    assert_eq!(task.title, "Member hover card");
    assert_eq!(task.description, "Hover a member's name");
    assert_eq!(shown_title(&finished), Some(("Member hover card", true)));
    assert_eq!(
        shown_label(&finished).as_deref(),
        Some("✓ Member hover card")
    );
    assert_eq!(
        shown_label(&member()).as_deref(),
        Some("Member hover card"),
        "not done: no mark"
    );
}

#[test]
fn the_card_and_the_row_show_the_same_title() {
    let cases = [
        // (task title, own title, subtitle, shown)
        (Some("Footer"), Some("Old"), None, Some("Footer")),
        (None, Some("Fix the footer"), None, Some("Fix the footer")),
        (
            Some("  "),
            Some("Fix the footer"),
            None,
            Some("Fix the footer"),
        ),
        (None, None, Some("Parser escapes"), Some("Parser escapes")),
        (None, None, None, None),
    ];
    for (task, title, subtitle, shown) in cases {
        let row = AgentSummary {
            title: title.map(str::to_owned),
            subtitle: subtitle.map(str::to_owned),
            task: task.map(|title| MemberTaskView {
                title: title.to_owned(),
                description: "What was asked".into(),
                done: false,
            }),
            ..member()
        };
        assert_eq!(shown_title(&row).map(|(title, _)| title), shown);
        let card = MemberCard::new(&row, &[], 0);
        assert_eq!(
            card.task.map(|task| task.title),
            shown.map(str::to_owned),
            "{task:?} {title:?} {subtitle:?}"
        );
    }
}

#[test]
fn a_task_round_trips_and_reads_when_fields_are_missing() {
    let task = member().task.unwrap();
    let json = serde_json::to_string(&task).unwrap();
    assert_eq!(serde_json::from_str::<MemberTaskView>(&json).unwrap(), task);
    let empty: MemberTaskView = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, MemberTaskView::default());
    assert!(!json.contains("done"), "not written while not done");
    let done = MemberTaskView { done: true, ..task };
    let json = serde_json::to_string(&done).unwrap();
    assert_eq!(serde_json::from_str::<MemberTaskView>(&json).unwrap(), done);
    let row: AgentSummary = serde_json::from_str(
        r#"{"id":"a","name":"n","zns_id":"","is_active":false,"record_count":0,"last_active":""}"#,
    )
    .unwrap();
    assert_eq!(row.task, None);
}

const MINUTE_MS: u64 = 60_000;

fn usage() -> MemberUsage {
    MemberUsage {
        models: vec!["claude-opus-4-1".into()],
        input_tokens: 12_400,
        output_tokens: 3_100,
        cache_read_tokens: 1_200_000,
        cache_write_tokens: 84_000,
        cost: Some("$1.24".into()),
        started_ms: Some(1_000),
    }
}

fn worked_in(repo: Option<&str>, branch: Option<&str>) -> AgentSummary {
    AgentSummary {
        workspace: Some(WorkspaceView {
            repo: repo.map(str::to_owned),
            branch: branch.map(str::to_owned),
            folder: Some("/work".into()),
        }),
        ..member()
    }
}

/// `label  value` per fact, `(value)` for a muted one.
fn said(card: &MemberCard, now_ms: u64) -> Vec<String> {
    card.facts(now_ms)
        .iter()
        .map(|fact| {
            let value = if fact.muted {
                format!("({})", fact.value)
            } else {
                fact.value.clone()
            };
            fact.label
                .map_or_else(|| value.clone(), |label| format!("{label} {value}"))
        })
        .collect()
}

#[test]
fn a_member_at_work_shows_its_usage_session_and_workspace() {
    let row = worked_in(Some("cypher-asi/aura-harness"), Some("aura/card"));
    let card = MemberCard::new(&row, &[], 0).with_usage(Some(usage()));
    let now = 1_000 + 72 * MINUTE_MS;
    assert_eq!(
        said(&card, now),
        [
            "Model claude-opus-4-1",
            "Tokens 12.4k in · 3.1k out",
            "Cache 1.2M read · 84.0k write",
            "Cost $1.24",
            "Session 1h 12m",
            "Repo cypher-asi/aura-harness",
            "Branch aura/card",
        ]
    );
    assert!(
        card.facts(now)
            .iter()
            .filter_map(|fact| fact.label)
            .all(|label| label.len() < FACT_LABEL_COLUMNS),
        "every label leaves a gap before its value"
    );
}

#[test]
fn unknown_facts_say_so_or_are_left_out() {
    let card = MemberCard::new(&member(), &[], 0);
    assert_eq!(
        said(&card, 0),
        [format!("({NO_CALLS})"), format!("({NO_WORKSPACE})")],
        "no usage, no workspace"
    );

    let unpriced = MemberUsage {
        models: vec!["local/qwen3".into(), "openrouter/z-ai/glm-9".into()],
        cost: None,
        started_ms: None,
        ..usage()
    };
    let card = MemberCard::new(&worked_in(None, Some("main")), &[], 0).with_usage(Some(unpriced));
    assert_eq!(
        said(&card, MINUTE_MS),
        [
            "Models local/qwen3, openrouter/z-ai/glm-9",
            "Tokens 12.4k in · 3.1k out",
            "Cache 1.2M read · 84.0k write",
            &format!("Cost ({NOT_PRICED})"),
            "Branch main",
        ],
        "no price, no start, no repo"
    );

    let unnamed = MemberUsage {
        models: Vec::new(),
        ..usage()
    };
    let blank = worked_in(Some("  "), None);
    let facts = said(
        &MemberCard::new(&blank, &[], 0).with_usage(Some(unnamed)),
        1_000,
    );
    assert_eq!(facts[0], "Tokens 12.4k in · 3.1k out", "no model named");
    assert_eq!(facts[3], "Session 0s");
    assert_eq!(
        facts.last(),
        Some(&format!("({NO_WORKSPACE})")),
        "a blank repo is none"
    );
}

#[test]
fn a_member_on_a_cloud_machine_shows_what_it_cost() {
    let machine = |per_hour: Option<&str>| MachineCostView {
        total: "€0.4210".into(),
        per_hour: per_hour.map(str::to_owned),
    };
    let row = worked_in(None, Some("main"));
    let at_work = MemberCard::new(&row, &[], 0)
        .with_usage(Some(usage()))
        .with_machine(Some(machine(Some("€0.0510/h"))), false);
    let facts = said(&at_work, 1_000);
    assert_eq!(
        &facts[4..],
        ["Session 0s", "Machine €0.4210 · €0.0510/h", "Branch main"]
    );

    let asleep = MemberCard::new(&row, &[], 0).with_machine(Some(machine(Some("€0.0510/h"))), true);
    assert_eq!(
        said(&asleep, 0),
        [
            format!("({NO_CALLS})"),
            "Machine €0.4210 · asleep".into(),
            "Branch main".into()
        ],
        "and before any model call"
    );
    let no_rate = MemberCard::new(&row, &[], 0).with_machine(Some(machine(None)), false);
    assert_eq!(said(&no_rate, 0)[1], "Machine €0.4210");
    assert!(!said(&MemberCard::new(&row, &[], 0), 0)
        .iter()
        .any(|fact| fact.starts_with("Machine")));
}
