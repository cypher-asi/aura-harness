use super::*;
use crate::grid::Metrics;
use aura_ui_terminal::view::chat::ChatDoc;

/// Blocks 1 to `roles.len()`, each of its role.
fn chat_of(roles: &[BlockRole], anchor: Option<ChatAnchor>) -> HostedChat {
    let blocks = (1..)
        .zip(roles)
        .map(|(id, role)| {
            Arc::new(ChatBlock {
                id,
                revision: 0,
                role: *role,
                elements: Vec::new(),
                links: Vec::new(),
            })
        })
        .collect();
    HostedChat {
        doc: ChatDoc { blocks },
        body: ratatui::layout::Rect::new(0, 0, 80, 20),
        text: ratatui::layout::Rect::new(10, 0, 60, 20),
        room: 0,
        input: None,
        following: anchor.is_none(),
        anchor,
        tail: Vec::new(),
        flash: None,
        copied: None,
    }
}

/// Blocks 1 to `n` of the agent.
fn chat(n: u64, anchor: Option<ChatAnchor>) -> HostedChat {
    let roles = vec![BlockRole::Agent; usize::try_from(n).unwrap()];
    chat_of(&roles, anchor)
}

/// `n` of the agent's blocks, then a message sent and its reply.
fn exchange(n: usize, anchor: Option<ChatAnchor>) -> HostedChat {
    let mut roles = vec![BlockRole::Agent; n];
    roles.extend([BlockRole::User, BlockRole::Agent]);
    chat_of(&roles, anchor)
}

fn space() -> Spacing {
    Spacing::of(&Metrics::new(14.0))
}

/// A body 400 pixels tall, `room` of them kept blank while following.
const fn scroll(slide: f32, room: f32) -> Scroll {
    Scroll {
        top: 0.0,
        bottom: 400.0,
        room,
        slide,
    }
}

fn placed(view: &HostedChat, slide: f32, height: f32) -> Vec<(u64, f32)> {
    place(view, space(), scroll(slide, 0.0), &mut |_| height)
}

/// The top of block `id` as placed.
fn top_of(placed: &[(u64, f32)], id: u64) -> Option<f32> {
    placed
        .iter()
        .find_map(|(at, top)| (*at == id).then_some(*top))
}

#[test]
fn a_jump_puts_its_block_at_the_top() {
    let anchor = ChatAnchor {
        block: 5,
        rows: 0,
        of: 4,
    };
    let view = chat(40, Some(anchor));
    let placed = placed(&view, 0.0, 50.0);
    let space = space();
    assert_eq!(placed[0], (5, space.pad / 2.0 + space.gap));
}

#[test]
fn the_top_goes_into_a_block_as_far_as_the_rows_did() {
    let half = ChatAnchor {
        block: 5,
        rows: 2,
        of: 4,
    };
    let space = space();
    let unit = space.gap + 100.0;
    let placed = placed(&chat(40, Some(half)), 0.0, 100.0);
    let top = space.pad / 2.0 - unit / 2.0 + space.gap;
    assert!((placed[0].1 - top).abs() < 0.01, "{placed:?}");
}

#[test]
fn the_slide_meets_the_next_row_without_a_jump() {
    let space = space();
    let at = |rows, slide| {
        let anchor = ChatAnchor {
            block: 5,
            rows,
            of: 4,
        };
        placed(&chat(40, Some(anchor)), slide, 100.0)[0].1
    };
    let slid = at(1, space.cell_h);
    let next = at(2, 0.0);
    assert!((slid - next).abs() < 0.01, "{slid} then {next}");
    assert!(
        at(1, space.cell_h / 2.0) < at(1, 0.0),
        "a slide moves it up"
    );
}

#[test]
fn new_blocks_below_keep_the_view_still_until_it_follows() {
    let anchor = ChatAnchor {
        block: 5,
        rows: 1,
        of: 4,
    };
    let before = placed(&chat(40, Some(anchor)), 0.0, 60.0);
    let after = placed(&chat(41, Some(anchor)), 0.0, 60.0);
    assert_eq!(before, after, "a reply streaming below moves nothing");

    let following = placed(&chat(41, None), 0.0, 60.0);
    let (last, top) = *following.last().unwrap();
    assert_eq!(last, 41);
    assert!((top + 60.0 + space().pad / 2.0 - 400.0).abs() < 0.01);
}

#[test]
fn near_the_end_the_chat_sits_on_its_end_rather_than_leave_a_gap() {
    let anchor = ChatAnchor {
        block: 39,
        rows: 0,
        of: 30,
    };
    let placed = placed(&chat(40, Some(anchor)), 0.0, 20.0);
    let (last, top) = *placed.last().unwrap();
    assert_eq!(last, 40);
    assert!((top + 20.0 + space().pad / 2.0 - 400.0).abs() < 0.01);
}

#[test]
fn following_puts_the_latest_sent_message_at_the_top_with_the_reply_below() {
    let space = space();
    let view = exchange(10, None);
    let placed = place(&view, space, scroll(0.0, 400.0 / 4.0), &mut |_| 40.0);
    let head = space.pad / 2.0 + space.gap;
    assert_eq!(placed[0], (11, head), "the sent message heads the view");
    assert_eq!(
        placed[1],
        (12, head + 40.0 + space.gap),
        "the reply under it"
    );
    assert_eq!(placed.len(), 2, "nothing above the sent message shows");
}

#[test]
fn the_sent_message_holds_still_until_the_reply_reaches_the_room_below() {
    let space = space();
    let room = 400.0 / 4.0;
    let line = 400.0 - room;
    let head = space.pad / 2.0 + space.gap;
    let view = exchange(5, None);
    let (mut still, mut followed) = (false, false);
    for step in 1..120 {
        #[allow(clippy::cast_precision_loss)]
        let reply = step as f32 * 5.0;
        let heights = &mut |block: &Arc<ChatBlock>| if block.id == 7 { reply } else { 40.0 };
        let placed = place(&view, space, scroll(0.0, room), heights);
        let reply_top = top_of(&placed, 7).expect("the reply shows");
        let end = reply_top + reply;
        let sent = top_of(&placed, 6);
        let excess = head + 40.0 + space.gap + reply - line;
        if excess.abs() < 0.01 {
            continue;
        }
        if excess < 0.0 {
            assert_eq!(sent, Some(head), "still while the reply is short");
            still = true;
        } else {
            assert!(
                (end - line).abs() < 0.01,
                "the end sits on the room line: {end}"
            );
            if let Some(sent) = sent {
                let moved = head - sent;
                assert!((moved - excess).abs() < 0.01, "up by the excess alone");
            }
            followed = true;
        }
    }
    assert!(still && followed, "both sides of the crossover were seen");
}

#[test]
fn a_short_chat_with_nothing_sent_sits_at_the_top() {
    let space = space();
    let view = chat(2, None);
    let placed = place(&view, space, scroll(0.0, 400.0 / 4.0), &mut |_| 40.0);
    assert_eq!(placed[0], (1, space.pad / 2.0));
    assert_eq!(placed[1], (2, space.pad / 2.0 + 40.0 + space.gap));
}

#[test]
fn scrolled_up_above_a_sent_message_at_the_top_keeps_its_place() {
    let space = space();
    let quarter = scroll(0.0, 400.0 / 4.0);
    let following = place(&exchange(5, None), space, quarter, &mut |_| 40.0);
    let anchor = ChatAnchor {
        block: 5,
        rows: 3,
        of: 4,
    };
    let view = exchange(5, Some(anchor));
    let placed = place(&view, space, quarter, &mut |_| 40.0);
    assert_eq!(placed[0].0, 5, "the block above the sent message shows");
    let (sent, head) = (top_of(&placed, 6).unwrap(), top_of(&following, 6).unwrap());
    assert!(sent > head, "the sent message lower than following: {sent}");
}
