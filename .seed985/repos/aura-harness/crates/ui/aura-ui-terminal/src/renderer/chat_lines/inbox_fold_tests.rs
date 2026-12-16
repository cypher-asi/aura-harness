use super::*;
use crate::app::ToggleTarget;
use crate::components::MessageRole;

/// Each block of `chat` laid out: whether it is the user's, its lines
/// under its sender's header, and whether a row of it opens a step.
fn inbox_blocks(chat: &VecDeque<Message>) -> Vec<(bool, Vec<String>, bool)> {
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut cache = ChatLineCache::default();
    cache.update(
        (chat, &[]),
        (60, Measure::GRID),
        &Theme::cyber(),
        "*",
        &groups,
    );
    (cache.blocks())
        .map(|block| {
            let header = block.lines[0].to_string();
            assert!(header.starts_with("PRC1 "), "its sender: {header}");
            let lines = block.lines[1..].iter().map(ToString::to_string).collect();
            let opens =
                (block.toggles.iter()).any(|toggle| matches!(toggle.target, ToggleTarget::Step(_)));
            (block.user, lines, opens)
        })
        .collect()
}

#[test]
fn a_message_from_another_agents_inbox_folds_to_one_line_until_opened() {
    let header = crate::inbox::header(
        crate::inbox::InboxKind::Assignment,
        "3f9a",
        "PRC1",
        "#site coordinator",
        "Fix the tokenizer",
    );
    let text = format!("{header}\n\nThe last token is dropped.\nDone is a passing test.");
    let mut chat = VecDeque::from([Message::new(MessageRole::User, &text)]);
    let drawn = inbox_blocks;

    assert_eq!(
        drawn(&chat),
        vec![(
            false,
            vec!["▸ PRC1 assigned: Fix the tokenizer".to_string()],
            true
        )]
    );

    if let Some(message) = chat.front_mut() {
        message.set_expanded(true);
    }
    let opened = drawn(&chat);
    let [(user, lines, opens)] = opened.as_slice() else {
        panic!("one block: {opened:#?}");
    };
    assert!(!*user, "another agent's, open or not");
    assert!(*opens, "it closes again");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Done is a passing test.")),
        "{lines:#?}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("(inbox")),
        "{lines:#?}"
    );
}
