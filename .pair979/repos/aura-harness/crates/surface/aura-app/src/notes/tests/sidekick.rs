//! The sidekick's side: ties of chats to notes, the note tools served
//! by the service, their refusals, and what a chat's turn is given.

use super::{note, Fixture};
use crate::notes::keeper::{Call, KeeperCall};
use crate::notes::{fit_turn, with_chat_note, NotesHandle, TextcatSource};
use aura_agent::AgentLoop;
use aura_core_notes::edit_ops::EditOp;
use aura_core_types::AgentId;
use aura_ui::events::{ChangeSource, NotesRequest, NotesUpdate};
use aura_ui::UiCommand;

fn agent() -> AgentId {
    AgentId::new([7; 32])
}

/// Ask the service what a sidekick tool would.
fn tool(fx: &mut Fixture, call: KeeperCall) -> Result<String, String> {
    let (answer, rx) = std::sync::mpsc::channel();
    fx.service.keeper(Call {
        agent: agent(),
        call,
        answer,
    });
    rx.recv().unwrap()
}

fn replace(old: &str, new: &str) -> KeeperCall {
    KeeperCall::Edit(EditOp::StrReplace {
        old_str: old.into(),
        new_str: new.into(),
    })
}

/// A fixture with `list.md` and a chat tied to it.
fn tied() -> Fixture {
    let mut fx = Fixture::opened();
    fx.put("list.md", "- a\n- b\n");
    fx.service.tie(agent(), note("list.md"));
    let sent = fx.sent();
    assert!(sent.contains(&NotesUpdate::ChatStarted {
        note: note("list.md"),
        agent: agent().to_hex(),
    }));
    fx
}

#[test]
fn a_chat_reads_its_own_note_and_others_by_name() {
    let mut fx = tied();
    fx.put("other.md", "elsewhere");
    let own = tool(&mut fx, KeeperCall::Read(None)).unwrap();
    assert!(
        own.starts_with("notes:list.md") && own.ends_with("- a\n- b\n"),
        "{own}"
    );
    let other = tool(&mut fx, KeeperCall::Read(Some("notes:other.md".into()))).unwrap();
    assert!(other.ends_with("elsewhere"));
    let found = tool(&mut fx, KeeperCall::Search("elsewhere".into())).unwrap();
    assert!(found.contains("notes:other.md:1"), "{found}");
}

#[test]
fn an_edit_needs_the_notes_switch_and_lands_as_one_change() {
    let mut fx = tied();
    let refused = tool(&mut fx, replace("- b", "- B")).unwrap_err();
    assert!(refused.contains("hasn't let you"), "{refused}");
    fx.ask(NotesRequest::SetEditSwitch {
        note: note("list.md"),
        on: true,
    });
    tool(&mut fx, replace("- b", "- B")).unwrap();
    let sent = fx.sent();
    let changed = sent.iter().any(|u| matches!(u, NotesUpdate::Changed { by: ChangeSource::Sidekick, edits, .. } if edits.len() == 1));
    assert!(changed, "{sent:?}");
    fx.ask(NotesRequest::Flush);
    assert_eq!(fx.read("list.md"), "- a\n- B\n");
    let sent = fx.ask(NotesRequest::Revisions(note("list.md")));
    assert!(
        matches!(sent.first(), Some(NotesUpdate::SetRevisions { revisions, .. }) if !revisions.is_empty())
    );
}

#[test]
fn edits_are_refused_for_missing_anchors_and_large_or_binary_notes() {
    let mut fx = tied();
    fx.ask(NotesRequest::SetEditSwitch {
        note: note("list.md"),
        on: true,
    });
    assert!(tool(&mut fx, replace("- z", "x"))
        .unwrap_err()
        .contains("not found"));
    assert!(tool(&mut fx, replace("- ", "x"))
        .unwrap_err()
        .contains("2 times"));
    let big = "x".repeat(aura_core_notes::limits::EDIT_LIMIT_BYTES + 1);
    fx.put("big.md", &big);
    fx.service.tie(agent(), note("big.md"));
    fx.ask(NotesRequest::SetEditSwitch {
        note: note("big.md"),
        on: true,
    });
    assert!(tool(&mut fx, replace("x", "y"))
        .unwrap_err()
        .contains("too large"));
    std::fs::write(fx.root_dir().join("pic.md"), [0_u8, 1, 2]).unwrap();
    fx.service.tie(agent(), note("pic.md"));
    fx.ask(NotesRequest::SetEditSwitch {
        note: note("pic.md"),
        on: true,
    });
    assert!(tool(&mut fx, replace("x", "y"))
        .unwrap_err()
        .contains("binary"));
}

#[test]
fn a_chat_about_no_note_has_none() {
    let mut fx = Fixture::opened();
    assert!(tool(&mut fx, KeeperCall::Read(None))
        .unwrap_err()
        .contains("no note"));
}

#[test]
fn a_chats_turn_gets_its_tools_a_round_limit_and_its_note_named() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(100);
    let paths = super::paths(dir.path(), TextcatSource::None);
    let notes = NotesHandle::start(paths, None, tx).unwrap();
    let names = |notes: Option<&NotesHandle>, who| {
        let (agent_loop, tools) = fit_turn(
            notes,
            who,
            AgentLoop::new(crate::session_helpers::default_agent_config("mock-model")),
            Vec::new(),
        );
        let names: Vec<String> = tools.into_iter().map(|t| t.name).collect();
        (names, agent_loop.config().max_iterations)
    };
    assert!(names(Some(&notes), agent()).0.is_empty(), "not a chat yet");
    notes.tie(agent(), note("list.md"));
    while !matches!(
        rx.blocking_recv(),
        Some(UiCommand::Notes(NotesUpdate::ChatStarted { .. }))
    ) {}
    assert_eq!(
        names(Some(&notes), agent()),
        (vec!["read_note".into(), "search_notes".into()], 9)
    );
    assert!(names(None, agent()).0.is_empty());
    let line = with_chat_note(Some(&notes), agent(), Some("rest".into())).unwrap();
    assert!(
        line.starts_with("This chat is about the note notes:list.md (list). You may not edit it.")
    );
    assert!(line.ends_with("\nrest"));
}
