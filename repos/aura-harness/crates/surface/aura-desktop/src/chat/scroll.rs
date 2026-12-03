//! Where the native chat's blocks go on screen as it scrolls.
//!
//! The App still scrolls the chat by its grid rows, so the wheel, page
//! keys, HISTORY jumps, following the end and the scrollbar keep one
//! source of truth (decision 14 of `docs/desktop-native-chat.md`). The
//! desktop lays a block out at its own height in pixels, so the top of
//! the body is put as far into the anchor block, the gap above it
//! included, as the grid's rows were into it: a block twice as tall in
//! pixels scrolls twice as many pixels per row. The glide's slide
//! between rows is scaled the same way, so a scroll moves without a jump
//! where the App takes its next row.
//!
//! Scrolled near the end, the blocks under the anchor may not reach the
//! bottom of the body when they are shorter in pixels than in rows; the
//! chat then sits on the end as if following, rather than leave a gap.

use super::look::Spacing;
use aura_ui_terminal::view::chat::{ChatAnchor, ChatBlock, HostedChat};
use std::sync::Arc;

/// Where the chat is scrolled to this frame, for placing its blocks.
#[derive(Debug, Clone, Copy)]
pub struct Scroll {
    /// The body's top and the bottom blocks may reach, in pixels
    pub top: f32,
    pub bottom: f32,
    /// Pixels of a grid row the chat is drawn higher than its rows say,
    /// the glide's slide
    pub slide: f32,
}

/// The blocks on screen and the top of each, in order. `height_of`
/// gives a block's painted height, painting it if it must.
pub fn place(
    view: &HostedChat,
    space: Spacing,
    scroll: Scroll,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Vec<(u64, f32)> {
    let blocks = &view.doc.blocks;
    let anchor = view.anchor.filter(|_| !view.following).and_then(|anchor| {
        let first = blocks.iter().position(|b| b.id == anchor.block)?;
        Some((first, anchor))
    });
    if let Some((first, anchor)) = anchor {
        if let Some(placed) = from_anchor(blocks, space, scroll, (first, anchor), height_of) {
            return placed;
        }
    }
    from_end(blocks, space, scroll, height_of)
}

/// The blocks from the anchor down; `None` when they end above the
/// bottom, so the chat sits on its end instead.
fn from_anchor(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    (first, anchor): (usize, ChatAnchor),
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Option<Vec<(u64, f32)>> {
    let gap = space.gap;
    let above = if first > 0 { gap } else { 0.0 };
    let unit = above + height_of(&blocks[first]);
    // Pixels per grid row of the anchor block, for the slide.
    #[allow(clippy::cast_precision_loss)]
    let scale = unit / (anchor.of.max(1) as f32 * space.cell_h);
    let mut y = scroll.top + space.pad / 2.0 - anchor.share() * unit - scroll.slide * scale;
    let mut placed = Vec::new();
    for (index, block) in blocks.iter().enumerate().skip(first) {
        if index > first || first > 0 {
            y += gap;
        }
        let height = height_of(block);
        placed.push((block.id, y));
        y += height;
        if y >= scroll.bottom {
            return Some(placed);
        }
    }
    (y + space.pad / 2.0 >= scroll.bottom).then_some(placed)
}

/// The blocks up from the end, the last one on the bottom of the body.
fn from_end(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Vec<(u64, f32)> {
    let mut y = scroll.bottom - space.pad / 2.0;
    let mut placed = Vec::new();
    for block in blocks.iter().rev() {
        y -= height_of(block);
        placed.push((block.id, y));
        y -= space.gap;
        if y <= scroll.top {
            break;
        }
    }
    placed.reverse();
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Metrics;
    use aura_ui_terminal::view::chat::{BlockRole, ChatDoc};

    /// Blocks 1 to `n`, each `height` pixels tall when painted.
    fn chat(n: u64, anchor: Option<ChatAnchor>) -> HostedChat {
        let blocks = (1..=n)
            .map(|id| {
                Arc::new(ChatBlock {
                    id,
                    revision: 0,
                    role: BlockRole::Agent,
                    elements: Vec::new(),
                    links: Vec::new(),
                })
            })
            .collect();
        HostedChat {
            doc: ChatDoc { blocks },
            body: ratatui::layout::Rect::new(0, 0, 80, 20),
            input: None,
            following: anchor.is_none(),
            anchor,
            tail: Vec::new(),
            flash: None,
        }
    }

    fn space() -> Spacing {
        Spacing::of(&Metrics::new(14.0))
    }

    fn placed(view: &HostedChat, slide: f32, height: f32) -> Vec<(u64, f32)> {
        let scroll = Scroll {
            top: 0.0,
            bottom: 400.0,
            slide,
        };
        place(view, space(), scroll, &mut |_| height)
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
}
