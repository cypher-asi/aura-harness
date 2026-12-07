//! Click targets in parenthesized external addresses.

use super::{native_chat::click, *};
use crate::chat::hits::ChatHit;
use aura_ui::events::{MessageData, MessageRole};

/// Probe the painted characters, rather than searching for any link hit:
/// a sender link or an oversized target must not satisfy this test.
fn check_parenthesized_url(stage: &mut Stage) {
    let url = format!(
        "https://example.com/{}guide?q=1&rev=2",
        "reference/".repeat(16)
    );
    stage.shell.tabs.front_mut().tui.hold_opened_links();
    for (source, rendered) in [
        (
            format!("Read [the deployment guide]({url}), then retry."),
            format!("Read the deployment guide ({url}), then retry."),
        ),
        (
            format!("See ({url}) for details."),
            format!("See ({url}) for details."),
        ),
    ] {
        stage
            .shell
            .commands([UiCommand::ShowMessage(MessageData::new(
                MessageRole::Assistant,
                source,
            ))]);
        stage.draw();
        stage.draw();
        let start = rendered.find(&url).expect("visible address");
        let last = check_url_hits(stage, &rendered, start, &url);
        let opened = stage.shell.tabs.front().tui.opened_links().len();
        click(stage, last);
        assert_eq!(
            &stage.shell.tabs.front().tui.opened_links()[opened..],
            &[url.as_str()]
        );
    }
}

fn check_url_hits(stage: &Stage, reply: &str, start: usize, url: &str) -> Point {
    use super::native_follow::view;
    use crate::chat::select::{part_text, Mark};

    let block = view(stage).doc.blocks.last().expect("reply");
    let element = (0..block.elements.len())
        .find(|&e| part_text(block, e, 0).as_deref() == Some(reply))
        .expect("the painted paragraph");
    let link = block
        .links
        .iter()
        .position(|u| u.as_ref() == url)
        .expect("the original address");
    let block = block.id;
    let chat = stage.shell.painter.chat();
    let point = |byte| {
        chat.point_of(Mark {
            block,
            element,
            part: 0,
            byte,
        })
        .expect("painted")
    };
    let end = start + url.len();
    let first = point(start);
    let last = point(end - 1);
    assert!(last.y > first.y, "the address itself must wrap");
    for byte in start..end {
        assert_eq!(
            chat.hit(point(byte)),
            Some(ChatHit::Link { block, link }),
            "URL byte {byte}"
        );
    }
    for byte in (0..start).chain(end..reply.len()) {
        assert!(
            matches!(chat.hit(point(byte)), Some(ChatHit::Text { block: b, .. }) if b == block),
            "plain text at byte {byte}"
        );
    }
    last
}

#[test]
fn parenthesized_url_in_an_agent_reply() {
    let mut stage = stage();
    stage.seed(false);
    check_parenthesized_url(&mut stage);
}

#[test]
fn parenthesized_url_in_a_coordinator_reply() {
    use aura_ui::events::{AgentSummary, ChannelSummary};

    let mut stage = stage();
    stage.seed(false);
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "docs".into(),
            coordinator_id: "a1".into(),
            members: vec![AgentSummary {
                id: "a1".into(),
                ..AgentSummary::default()
            }],
            ..ChannelSummary::default()
        }])]);
    stage.shell.tabs.front_mut().tui.open_channel_by_id("c1");
    check_parenthesized_url(&mut stage);
}
