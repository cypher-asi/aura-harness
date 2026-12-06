//! A member whose unshipped work is at risk shows so in `<members_now>`
//! (acceptance 5, R4.2).

use super::super::*;
use super::support::{add_member, new_channel};
use crate::event_loop::checkpoints::CheckpointConfig;
use crate::event_loop::subagents::tests::fixture;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed};

/// A failed checkpoint that read 2 commits and 1 file.
fn failed() -> Failed {
    Failed {
        branch: Some("aura/x".into()),
        ahead: vec!["a1 one".into(), "b2 two".into()].into(),
        dirty: vec![" M lib.rs".into()].into(),
        ..Failed::new(FailKind::Network, "could not read from remote")
    }
}

#[tokio::test]
async fn changes_unsaved_for_more_than_30_minutes_show_as_work_at_risk() {
    let fixture = fixture("unused");
    let channel = create_channel(&fixture.hub, new_channel("site"))
        .await
        .unwrap();
    let lead = channel.coordinator;
    let member = add_member(&fixture, lead, "reviewer");
    let book = &fixture.hub.coordinated.checkpoints.book;
    let now = aura_core_types::time::now_ms();
    let config = CheckpointConfig::default();

    book.record(member, &Err(failed()), now - 5 * 60_000, config);
    let fresh = members_now(&fixture.hub, lead).unwrap();
    assert!(
        !fresh.contains("work at risk"),
        "5 minutes is not yet: {fresh}"
    );

    let book_entry = book.entry(member).unwrap();
    assert_eq!(book_entry.failures, 1);
    book.record(member, &Ok(Default::default()), now - 40 * 60_000, config);
    book.record(member, &Err(failed()), now - 31 * 60_000, config);
    let now_line = members_now(&fixture.hub, lead).unwrap();
    assert!(
        now_line
            .contains("work at risk: 2 commit(s), 1 file(s) unsaved, last checkpoint 40 min ago"),
        "{now_line}"
    );
}
