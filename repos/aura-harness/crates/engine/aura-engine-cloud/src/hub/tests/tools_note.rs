//! The commit-tools decision a cloud turn's prompt carries.

#[test]
fn the_commit_tools_note_names_both_builds_git_ship_the_decision_and_why() {
    let off = crate::hub::ToolsDecision {
        node_build: None,
        hub_build: Some("6d654afdee60cde6".into()),
        offers_ship: false,
        on: false,
    };
    let note = off.note();
    assert!(note.contains("node build none"), "{note}");
    assert!(note.contains("hub build 6d654afdee60cde6"), "{note}");
    assert!(note.contains("git_ship offered: no"), "{note}");
    assert!(note.contains("commit tools off"), "{note}");
    assert!(note.contains("unreadable claim answer"), "{note}");
    let on = crate::hub::ToolsDecision {
        node_build: Some("6d654afdee60cde6".into()),
        offers_ship: true,
        on: true,
        ..off
    };
    assert!(
        on.line().contains("on: the node runs the hub's build"),
        "{}",
        on.line()
    );
}
