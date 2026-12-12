use super::*;
use crate::grid::Metrics;
use aura_ui_terminal::view::chat::{BlockRole, ChatDoc};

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
                copies: Vec::new(),
                toggles: Vec::new(),
            })
        })
        .collect();
    HostedChat {
        doc: ChatDoc { blocks },
        body: ratatui::layout::Rect::new(0, 0, 80, 20),
        text: ratatui::layout::Rect::new(10, 0, 60, 20),
        gutter: 0,
        input: None,
        following: anchor.is_none(),
        anchor,
        tail: Vec::new(),
        thought: None,
        tool: None,
        flash: None,
        copied: None,
        copied_row: None,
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

/// A body 400 pixels tall, full bleed, the runway half of it.
const RUNWAY: f32 = 200.0;

/// Where the chat's end sits following it: the runway over the bottom.
const END: f32 = 400.0 - RUNWAY;

fn scroll(slide: f32) -> Scroll {
    Scroll {
        top: 0.0,
        bottom: 400.0,
        runway: RUNWAY,
        slide,
        above: 0.0,
        below: 0.0,
    }
}

fn placed(view: &HostedChat, slide: f32, height: f32) -> Vec<(u64, f32)> {
    place(view, space(), scroll(slide), &mut |_| height)
}

/// The top of block `id` as placed.
fn top_of(placed: &[(u64, f32)], id: u64) -> Option<f32> {
    placed
        .iter()
        .find_map(|(at, top)| (*at == id).then_some(*top))
}

/// Where the last block placed ends, each block `height` tall.
fn end_of(placed: &[(u64, f32)], height: f32) -> f32 {
    placed.last().map(|(_, top)| top + height).unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn scrolled_to_the_top_the_first_block_is_a_gap_under_the_body_top() {
    let anchor = ChatAnchor {
        block: 1,
        rows: 0,
        of: 4,
    };
    for height in [20.0, 50.0, 300.0] {
        let placed = placed(&chat(40, Some(anchor)), 0.0, height);
        assert_eq!(placed[0], (1, space().gap), "blocks {height} px tall");
    }
}

#[test]
fn a_jump_puts_its_block_a_gap_under_the_top() {
    let anchor = ChatAnchor {
        block: 5,
        rows: 0,
        of: 4,
    };
    let view = chat(40, Some(anchor));
    let placed = placed(&view, 0.0, 50.0);
    assert_eq!(placed[0], (5, space().gap), "the gap above it is its own");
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
    let top = -unit / 2.0 + space.gap;
    assert!(close(placed[0].1, top), "{placed:?}");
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
    assert!(close(slid, next), "{slid} then {next}");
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
    assert_eq!(following.last().unwrap().0, 41);
    assert!(close(end_of(&following, 60.0), END), "{following:?}");
}

#[test]
fn following_a_long_chat_the_last_block_ends_the_runway_over_the_bottom() {
    for height in [7.0, 40.0, 130.0, 900.0] {
        let placed = placed(&chat(40, None), 0.0, height);
        assert_eq!(placed.last().unwrap().0, 40);
        let end = end_of(&placed, height);
        assert!(close(end, END), "blocks {height} px tall end at {end}");
        // The block above the first shown is off the top: at most the
        // gap between them shows.
        assert!(placed[0].1 <= space().gap, "the top is filled: {placed:?}");
    }
}

#[test]
fn near_the_end_the_chat_sits_on_its_end_rather_than_leave_a_gap() {
    let anchor = ChatAnchor {
        block: 39,
        rows: 0,
        of: 30,
    };
    let placed = placed(&chat(40, Some(anchor)), 0.0, 20.0);
    assert_eq!(placed.last().unwrap().0, 40);
    assert!(close(end_of(&placed, 20.0), END), "{placed:?}");
}

#[test]
fn scrolled_up_the_blocks_run_down_to_the_bottom_and_are_cut_there() {
    let anchor = ChatAnchor {
        block: 10,
        rows: 0,
        of: 4,
    };
    let placed = placed(&chat(40, Some(anchor)), 0.0, 50.0);
    let end = end_of(&placed, 50.0);
    assert!(end >= 400.0, "past the bottom, no margin over it: {end}");
    assert!(end < 400.0 + 50.0 + space().gap, "no more: {placed:?}");
}

#[test]
fn a_short_chat_sits_a_gap_under_the_body_top() {
    let space = space();
    for view in [chat(2, None), exchange(0, None)] {
        let placed = place(&view, space, scroll(0.0), &mut |_| 40.0);
        assert_eq!(placed[0], (1, space.gap));
        assert_eq!(placed[1], (2, 40.0 + 2.0 * space.gap));
    }
}

#[test]
fn an_empty_chat_places_nothing() {
    assert!(placed(&chat(0, None), 0.0, 40.0).is_empty());
}

/// `scroll(0.0)` reaching `above` over its top and `below` under its
/// bottom.
fn reaching(above: f32, below: f32) -> Scroll {
    Scroll {
        above,
        below,
        ..scroll(0.0)
    }
}

/// Fails unless every block of `plain` is in `reached` at the same top.
fn assert_kept(plain: &[(u64, f32)], reached: &[(u64, f32)]) {
    for &(id, top) in plain {
        assert_eq!(top_of(reached, id), Some(top), "block {id} stays");
    }
}

#[test]
fn reaching_over_the_top_places_the_blocks_above_the_anchor() {
    let anchor = ChatAnchor {
        block: 10,
        rows: 0,
        of: 4,
    };
    let (view, space) = (chat(40, Some(anchor)), space());
    let plain = place(&view, space, reaching(0.0, 0.0), &mut |_| 50.0);
    assert_eq!(plain[0].0, 10, "the anchor heads the body");
    let reached = place(&view, space, reaching(120.0, 0.0), &mut |_| 50.0);
    assert_kept(&plain, &reached);
    let over: Vec<u64> = reached.iter().map(|(id, _)| *id).take(3).collect();
    assert_eq!(over, [7, 8, 9], "the blocks over it, in order");
    let unit = 50.0 + space.gap;
    assert!(close(reached[2].1, plain[0].1 - unit), "{reached:?}");
    assert!(reached[0].1 <= -120.0, "as far up as the reach");
}

#[test]
fn reaching_over_the_top_of_a_following_chat_places_the_blocks_above() {
    let (view, space) = (chat(40, None), space());
    let plain = place(&view, space, reaching(0.0, 0.0), &mut |_| 50.0);
    let reached = place(&view, space, reaching(200.0, 0.0), &mut |_| 50.0);
    assert_kept(&plain, &reached);
    assert!(reached.len() > plain.len(), "more blocks: {reached:?}");
    // At most the gap over the first block shows, as at the top.
    assert!(reached[0].1 <= -200.0 + space.gap, "as far up as the reach");
}

#[test]
fn reaching_under_the_bottom_places_the_blocks_below() {
    let anchor = ChatAnchor {
        block: 5,
        rows: 0,
        of: 4,
    };
    let (view, space) = (chat(40, Some(anchor)), space());
    let plain = place(&view, space, reaching(0.0, 0.0), &mut |_| 50.0);
    let reached = place(&view, space, reaching(0.0, 150.0), &mut |_| 50.0);
    assert_kept(&plain, &reached);
    let end = end_of(&reached, 50.0);
    assert!(end >= 550.0 - space.gap, "as far down as the reach: {end}");
}

#[test]
fn a_short_chat_reaching_over_its_top_stays_on_it() {
    let space = space();
    let placed = place(&chat(2, None), space, reaching(300.0, 0.0), &mut |_| 40.0);
    assert_eq!(placed[0], (1, space.gap));
}

/// Place `view`, block `reply` `height` pixels tall and every other 40.
fn with_reply(view: &HostedChat, reply: u64, height: f32) -> Vec<(u64, f32)> {
    let heights = &mut |block: &Arc<ChatBlock>| if block.id == reply { height } else { 40.0 };
    place(view, space(), scroll(0.0), heights)
}

#[test]
fn the_latest_message_heads_the_body_until_its_reply_reaches_the_runway() {
    // 40 blocks, then the message sent (41) and its reply (42) growing,
    // the grid following its end.
    let view = exchange(40, None);
    let space = space();
    let (mut held, mut followed) = (0, 0);
    let mut was = space.gap;
    for step in 1..200 {
        #[allow(clippy::cast_precision_loss)]
        let reply = step as f32 * 5.0;
        let placed = with_reply(&view, 42, reply);
        let sent = top_of(&placed, 41);
        let end = top_of(&placed, 42).expect("the reply shows") + reply;
        // Its gap, the message, the reply's gap and the reply.
        if space.gap + 40.0 + space.gap + reply <= END {
            assert_eq!(sent, Some(space.gap), "a reply {reply} px: on top");
            assert!(close(end, 2.0 * space.gap + 40.0 + reply), "blank under it");
            held += 1;
        } else {
            assert!(close(end, END), "following on the runway: {end}");
            followed += 1;
            // Once it is above the top it is no longer placed.
            let Some(now) = sent else { break };
            assert!(was - now <= 5.0 + 0.01, "moved {} at {reply}", was - now);
            was = now;
            continue;
        }
        was = sent.unwrap_or(was);
    }
    assert!(held > 0 && followed > 0, "both sides: {held} {followed}");
}

#[test]
fn in_a_short_chat_the_latest_message_heads_the_body_the_history_above() {
    let space = space();
    let placed = with_reply(&exchange(2, None), 4, 40.0);
    assert_eq!(top_of(&placed, 3), Some(space.gap), "{placed:?}");
    assert!(top_of(&placed, 1).is_none_or(|top| top < 0.0), "{placed:?}");
}

#[test]
fn a_chat_with_no_message_sent_ends_on_the_runway() {
    let placed = placed(&chat(40, None), 0.0, 40.0);
    assert!(close(end_of(&placed, 40.0), END), "{placed:?}");
}
