//! The saved inbox's file: round trips, bad files, limits, and entries
//! for agents that are gone.

use super::file::{
    self, SavedKind, SavedNotice, SavedOwed, SavedQueued, SavedRequest, MAX_BYTES, MAX_QUEUED,
    VERSION,
};
use super::snapshot::live_entries;
use super::*;
use crate::event_loop::subagents::tests::fixture;
use tempfile::TempDir;

fn owed(agent: &str, from: &str, id: &str, withdrawn: bool) -> SavedOwed {
    SavedOwed {
        agent: agent.to_string(),
        id: id.to_string(),
        kind: SavedKind::Assignment,
        from: from.to_string(),
        thread: "inbox:0123456789abcdef".to_string(),
        subject: "Footer".to_string(),
        todo: Some("3".to_string()),
        withdrawn,
        taken: false,
        fresh: false,
        follow_up: false,
        follows_on: false,
        pushes: Some(Vec::new()),
        brief: String::new(),
    }
}

fn queued(agent: &str, text: &str) -> SavedQueued {
    SavedQueued {
        agent: agent.to_string(),
        text: text.to_string(),
        request: SavedRequest::New,
        ..SavedQueued::default()
    }
}

fn sample() -> Snapshot {
    let (a, b) = ("ab".repeat(32), "cd".repeat(32));
    Snapshot {
        owed: vec![owed(&a, &b, "1", false), owed(&a, &b, "2", true)],
        queued: vec![queued(
            &a,
            "PRC1: Footer\n(inbox assignment 1 from PRC1, x)",
        )],
        outbox: vec![SavedNotice {
            attachments: Vec::new(),
            to: b,
            shown: "✉ REN4 replied: Footer".to_string(),
            prompt: "REN4 replied: Footer\n(inbox reply 9 from REN4, y)\n\nDone.".to_string(),
            kind: SavedKind::Reply,
            urgent: false,
        }],
        ..Snapshot::default()
    }
}

#[test]
fn a_saved_inbox_reads_back_as_it_was_written() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(SAVED_FILE);
    file::save(&path, &sample()).unwrap();
    assert_eq!(file::load(&path), sample());
    assert!(
        !path.with_extension("json.tmp").exists(),
        "the temporary file is renamed away"
    );
}

#[test]
fn a_missing_file_is_an_empty_inbox() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        file::load(&dir.path().join(SAVED_FILE)),
        Snapshot::default()
    );
}

#[test]
fn a_bad_file_is_an_empty_inbox_and_the_next_save_replaces_it() {
    let wrong_version = serde_json::to_vec(&Snapshot {
        version: VERSION + 1,
        ..sample()
    })
    .unwrap();
    let too_large = vec![b' '; usize::try_from(MAX_BYTES).unwrap() + 1];
    let cases: [(&str, &[u8]); 4] = [
        ("corrupt", b"{\"version\": 1, \"owed\": [tr"),
        ("not this shape", b"[1, 2, 3]"),
        ("another version", &wrong_version),
        ("too large", &too_large),
    ];
    for (case, bytes) in cases {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(SAVED_FILE);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(file::load(&path), Snapshot::default(), "{case}");
        file::save(&path, &sample()).unwrap();
        assert_eq!(file::load(&path), sample(), "{case}: replaced");
    }
}

#[test]
fn a_saved_inbox_keeps_within_its_limits_oldest_first() {
    let agent = "ab".repeat(32);
    let snapshot = Snapshot {
        queued: (0..MAX_QUEUED + 5)
            .map(|at| queued(&agent, &at.to_string()))
            .collect(),
        ..Snapshot::default()
    }
    .capped();
    assert_eq!(snapshot.queued.len(), MAX_QUEUED);
    assert_eq!(snapshot.queued[0].text, "0");
    assert_eq!(
        snapshot.queued[MAX_QUEUED - 1].text,
        (MAX_QUEUED - 1).to_string()
    );
}

#[tokio::test]
async fn entries_for_agents_gone_or_archived_are_dropped_on_restore() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let (member, coordinator, archived) = {
        let mut registry = lock(&hub.registry);
        let member = registry.active().agent_id();
        let coordinator = registry.create(Some("Lead".into())).unwrap().agent_id();
        let archived = registry.create(Some("Old".into())).unwrap().agent_id();
        registry.archive(archived).unwrap();
        (member, coordinator, archived)
    };
    let (member, coordinator, archived) =
        (member.to_hex(), coordinator.to_hex(), archived.to_hex());
    let unknown = "ef".repeat(32);
    let snapshot = Snapshot {
        owed: vec![
            owed(&member, &coordinator, "kept", true),
            owed(&member, &unknown, "unknown sender", false),
            owed(&archived, &coordinator, "archived member", false),
            owed("not hex", &coordinator, "bad id", false),
        ],
        queued: vec![queued(&member, "kept"), queued(&archived, "dropped")],
        ..Snapshot::default()
    };

    let restored = live_entries(hub, snapshot);
    let ids: Vec<&str> = restored.owed.iter().map(|(_, o)| o.id.as_str()).collect();
    assert_eq!(ids, ["kept"]);
    let (_, kept) = &restored.owed[0];
    assert!(kept.withdrawn, "taken back stays taken back");
    assert_eq!(kept.todo.as_deref(), Some("3"));
    assert_eq!(kept.from.to_hex(), coordinator);
    let texts: Vec<&str> = restored.queued.iter().map(|q| q.1.text.as_str()).collect();
    assert_eq!(texts, ["kept"]);
}

#[test]
fn the_factory_stages_round_trip_and_a_file_from_before_them_has_none() {
    use crate::event_loop::factory::saved::{SavedFlow, SavedStage, MAX_FLOWS};
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(file::SAVED_FILE);
    let flow = |n: usize| SavedFlow {
        agent: format!("{n:064x}"),
        stage: SavedStage::Building,
        plan: Some(".aura/plans/footer.plan.md".to_string()),
        prompt: None,
        pending: true,
        running: false,
        handed_out: n.is_multiple_of(2),
        review: None,
    };
    let snapshot = Snapshot {
        flows: (0..MAX_FLOWS + 5).map(flow).collect(),
        ..sample()
    }
    .capped();
    assert_eq!(snapshot.flows.len(), MAX_FLOWS, "bounded, oldest kept");
    file::save(&path, &snapshot).unwrap();
    assert_eq!(file::load(&path), snapshot);

    // A stage saved before handed-out tasks were told apart is no such task.
    let mut older = serde_json::to_value(flow(0)).unwrap();
    older.as_object_mut().unwrap().remove("handed_out");
    let read: SavedFlow = serde_json::from_value(older).unwrap();
    assert!(!read.handed_out);

    // A file written before the stages were kept reads with none.
    let mut old: serde_json::Value = serde_json::to_value(sample()).unwrap();
    old.as_object_mut().unwrap().remove("flows");
    std::fs::write(&path, old.to_string()).unwrap();
    assert_eq!(file::load(&path), sample());
}

#[test]
fn a_taken_report_stays_taken_across_a_restart_and_an_older_file_reads_untaken() {
    let taken = SavedOwed {
        taken: true,
        ..owed("a", "b", "r1", false)
    };
    let json = serde_json::to_value(&taken).unwrap();
    assert_eq!(json["taken"], serde_json::json!(true));
    let back: SavedOwed = serde_json::from_value(json).unwrap();
    assert!(back.taken, "the turn that ends its work still answers it");

    let mut older = serde_json::to_value(owed("a", "b", "r2", false)).unwrap();
    assert!(older.get("taken").is_none(), "not written when untaken");
    older.as_object_mut().unwrap().remove("taken");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert!(!read.taken);
}

#[test]
fn a_fresh_assignment_starts_fresh_after_a_restart_and_an_older_file_carries_on() {
    let fresh = SavedOwed {
        fresh: true,
        ..owed("a", "b", "a1", false)
    };
    let back: SavedOwed = serde_json::from_value(serde_json::to_value(&fresh).unwrap()).unwrap();
    assert!(back.fresh);
    let older = serde_json::to_value(owed("a", "b", "a2", false)).unwrap();
    assert!(older.get("fresh").is_none(), "not written when not fresh");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert!(!read.fresh);
}

#[test]
fn what_a_member_pushed_survives_a_restart_and_an_older_file_knows_nothing() {
    let pushed = SavedOwed {
        pushes: Some(vec!["aura/footer-rev1".to_string()]),
        ..owed("a", "b", "p1", false)
    };
    let back: SavedOwed = serde_json::from_value(serde_json::to_value(&pushed).unwrap()).unwrap();
    assert_eq!(back.pushes, pushed.pushes);
    let mut older = serde_json::to_value(owed("a", "b", "p2", false)).unwrap();
    older.as_object_mut().unwrap().remove("pushes");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert_eq!(read.pushes, None, "not known: its report proves nothing");
}

#[test]
fn an_assignments_brief_survives_a_restart_and_an_older_file_reads_none() {
    let briefed = SavedOwed {
        brief: "Hover a member's name to see its card.".to_string(),
        ..owed("a", "b", "b1", false)
    };
    let back: SavedOwed = serde_json::from_value(serde_json::to_value(&briefed).unwrap()).unwrap();
    assert_eq!(back.brief, briefed.brief);
    let older = serde_json::to_value(owed("a", "b", "b2", false)).unwrap();
    assert!(older.get("brief").is_none(), "not written when empty");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert!(read.brief.is_empty());
}

#[tokio::test]
async fn a_finished_task_survives_a_restart_and_an_older_file_reads_none() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let (member, archived) = {
        let mut registry = lock(&hub.registry);
        let member = registry.active().agent_id();
        let archived = registry.create(Some("Old".into())).unwrap().agent_id();
        registry.archive(archived).unwrap();
        (member, archived)
    };
    let inbox = Inbox::default();
    let footer = ("Footer".to_string(), "Fix the footer's links.".to_string());
    {
        let mut state = lock(&inbox.state);
        state.finished.insert(member, footer.clone());
        state.finished.insert(archived, footer.clone());
    }
    let snapshot = super::snapshot::build(&inbox, &super::snapshot::LoopPart::default());
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(file::SAVED_FILE);
    file::save(&path, &snapshot).unwrap();
    let restored = live_entries(hub, file::load(&path));
    assert_eq!(
        restored.finished,
        [(member, footer)],
        "the archived one goes"
    );

    let mut older = serde_json::to_value(Snapshot::default()).unwrap();
    assert!(
        older["threads"].get("finished").is_none(),
        "not written when empty"
    );
    older["threads"] = serde_json::json!({ "reports": [] });
    let read: Snapshot = serde_json::from_value(older).unwrap();
    assert!(read.threads.finished.is_empty());
}

#[test]
fn a_follow_up_stays_one_after_a_restart_and_an_older_file_reads_none() {
    let follow_up = SavedOwed {
        follow_up: true,
        ..owed("a", "b", "f1", false)
    };
    let json = serde_json::to_value(&follow_up).unwrap();
    let back: SavedOwed = serde_json::from_value(json).unwrap();
    assert!(back.follow_up, "its answer still folds into the report");
    let older = serde_json::to_value(owed("a", "b", "f2", false)).unwrap();
    assert!(older.get("follow_up").is_none(), "not written when not one");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert!(!read.follow_up);
}

#[test]
fn work_that_follows_on_still_builds_after_a_restart_and_an_older_files_plans_first() {
    let follows_on = SavedOwed {
        follows_on: true,
        ..owed("a", "b", "f1", false)
    };
    let json = serde_json::to_value(&follows_on).unwrap();
    let back: SavedOwed = serde_json::from_value(json).unwrap();
    assert!(
        back.follows_on,
        "a restart doesn't send it back to planning"
    );
    let older = serde_json::to_value(owed("a", "b", "f2", false)).unwrap();
    assert!(older.get("follows_on").is_none(), "not written when not");
    let read: SavedOwed = serde_json::from_value(older).unwrap();
    assert!(!read.follows_on, "it plans first, as it did");
}

#[tokio::test]
async fn mail_sent_into_a_turn_stays_in_the_outbox_until_the_turn_ends() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let _notices = hub.take_notices();
    let (member, other) = (AgentId::new([7; 32]), AgentId::new([8; 32]));
    let prompt = "COO2: Footer\n(inbox message 1a from COO2, coordinator)\n\nKeep the tabs.";
    let notice = Notice {
        to: member,
        shown: String::new(),
        prompt: prompt.to_string(),
        inbox: Some(InboxKind::Request),
        topic: None,
        urgent: false,
    };
    send(hub, notice).unwrap();
    let outbox = || lock(&hub.inbox.saved.outbox).len();

    keep_until_turn_ends(hub, member, prompt);
    turn_ended(hub, other);
    assert_eq!(outbox(), 1, "another agent's turn keeps it");
    turn_ended(hub, member);
    assert_eq!(outbox(), 0, "its turn ended: it left");
}
