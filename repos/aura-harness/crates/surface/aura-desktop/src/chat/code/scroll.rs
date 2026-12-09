//! A code block's lines scroll sideways inside its box rather than wrap
//! or run past it (decision, see `docs/desktop-native-chat.md`, "Code
//! blocks"): code keeps its columns, and nothing of it is drawn outside
//! the box, which never widens the chat.
//!
//! [`CodeWindow`] is the geometry of one block: where its text starts,
//! the edges its glyphs are cut to, how much wider its longest line is
//! than its text area, and its scroll bar's thumb. [`CodeScrolls`] keeps
//! how far each block was scrolled, by its block and element, so a block
//! painted again (a reply still streaming, a scroll of the chat) stays
//! where the user left it.

use rustc_hash::FxHashMap;

/// Columns of the box's inset a glyph cut at the window's edge may still
/// reach into, so the first glyph of an unscrolled line keeps its
/// antialiased edge.
const BLEED: f32 = 0.5;
/// The thumb's height in pixels; its corners are the style guide's
/// `radius` (3 px), a pill.
pub(super) const THUMB_HEIGHT: f32 = 6.0;
/// Corner radius of the thumb, `radius` in the style guide.
pub(super) const THUMB_RADIUS: u8 = 3;
/// The shortest thumb, in columns, so a very long line still leaves
/// something to grab.
const THUMB_MIN_COLUMNS: f32 = 4.0;

/// How far each code block in the chat is scrolled sideways, in pixels,
/// by its block's id and its element's index. A block missing is at its
/// start. Kept for as long as the painter lives: only blocks the user
/// scrolled have an entry.
#[derive(Debug, Default)]
pub struct CodeScrolls(FxHashMap<(u64, usize), f32>);

impl CodeScrolls {
    /// How far element `element` of block `block` was scrolled.
    pub fn get(&self, block: u64, element: usize) -> f32 {
        self.0.get(&(block, element)).copied().unwrap_or(0.0)
    }

    /// Scroll element `element` of block `block` to `to` pixels, kept
    /// between its start and `overflow`. Returns whether it moved.
    pub fn set(&mut self, (block, element): (u64, usize), to: f32, overflow: f32) -> bool {
        let to = clamp(to, overflow);
        let before = self.get(block, element);
        if (to - before).abs() < f32::EPSILON {
            return false;
        }
        self.0.insert((block, element), to);
        true
    }
}

/// `scroll` kept between 0 and `overflow` (0 when either is not a
/// number).
fn clamp(scroll: f32, overflow: f32) -> f32 {
    let overflow = if overflow.is_finite() {
        overflow.max(0.0)
    } else {
        0.0
    };
    if scroll.is_finite() {
        scroll.clamp(0.0, overflow)
    } else {
        0.0
    }
}

/// Where a code block's text goes across the window, all in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CodeWindow {
    /// The text area's left and right edges: an unscrolled line starts at
    /// the left one, and the longest line scrolled to its end stops at
    /// the right one
    pub(super) text: (f32, f32),
    /// The edges glyphs are cut to: the text area, half a column wider
    /// each side ([`BLEED`])
    pub(super) clip: (f32, f32),
    /// How much wider the longest line is than the text area
    pub(super) overflow: f32,
    /// How far the lines are scrolled, between 0 and `overflow`
    pub(super) scroll: f32,
    /// The shortest thumb
    min_thumb: f32,
}

impl CodeWindow {
    /// The window of a box from `left` to `right` whose text is inset
    /// `inset` pixels from each side, in columns `cell` pixels wide, its
    /// longest line `widest` pixels wide and scrolled `scroll` pixels.
    pub(super) fn new(
        (left, right): (f32, f32),
        (inset, cell): (f32, f32),
        widest: f32,
        scroll: f32,
    ) -> Self {
        let text = (left + inset, (right - inset).max(left + inset));
        let bleed = cell * BLEED;
        let overflow = (widest - (text.1 - text.0)).max(0.0);
        Self {
            text,
            clip: (text.0 - bleed, text.1 + bleed),
            overflow,
            scroll: clamp(scroll, overflow),
            min_thumb: cell * THUMB_MIN_COLUMNS,
        }
    }

    /// Whether its longest line is wider than its text area, so it
    /// scrolls and shows a thumb.
    pub(super) fn scrolls(&self) -> bool {
        self.overflow >= 1.0
    }

    /// Where a line's layout starts across the window.
    pub(super) fn origin(&self) -> f32 {
        self.text.0 - self.scroll
    }

    /// The thumb's length: the share of the longest line the text area
    /// shows, at least [`THUMB_MIN_COLUMNS`] and at most the track.
    fn thumb_length(&self) -> f32 {
        let track = self.text.1 - self.text.0;
        (track * track / (track + self.overflow))
            .max(self.min_thumb)
            .min(track)
    }

    /// Pixels the thumb moves from one end of its track to the other.
    pub(super) fn travel(&self) -> f32 {
        (self.text.1 - self.text.0 - self.thumb_length()).max(0.0)
    }

    /// The thumb's left and right edges, on a track as wide as the text
    /// area, when the block scrolls.
    pub(super) fn thumb(&self) -> Option<(f32, f32)> {
        if !self.scrolls() {
            return None;
        }
        let x0 = self.text.0 + self.travel() * self.scroll / self.overflow;
        Some((x0, x0 + self.thumb_length()))
    }
}

/// Where a thumb dragged `moved` pixels sideways puts the lines, from
/// `from` pixels scrolled, the thumb traveling `travel` pixels over the
/// lines' `overflow`.
pub fn dragged(from: f32, moved: f32, (overflow, travel): (f32, f32)) -> f32 {
    if travel <= 0.0 {
        return from;
    }
    clamp(from + moved * overflow / travel, overflow)
}

/// The thumb's pill inside its spot `rect`, which takes the whole row
/// under the code so it is easy to grab: [`THUMB_HEIGHT`] tall, centred.
pub(super) fn thumb_pill([x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
    let middle = f32::midpoint(y0, y1);
    let half = THUMB_HEIGHT / 2.0;
    [x0, (middle - half).round(), x1, (middle + half).round()]
}

#[cfg(test)]
mod tests;
