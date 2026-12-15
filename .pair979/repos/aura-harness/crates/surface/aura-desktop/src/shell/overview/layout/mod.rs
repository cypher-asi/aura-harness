//! Where the overview puts each desktop: one row of thumbnails across
//! the part of the window under the tab bar, a narrower `+` card at its
//! end, centred when it fits and scrolled to the desktop in front when
//! it doesn't.
//!
//! The desktop in front is drawn [`FRONT_SCALE`] times the size of the
//! others, which is how it stands out; there is no outline. Every slot is
//! centred on one middle line with its number under it, so the others sit
//! either side of the front one, a gap apart, never overlapping. While
//! the front glides from one desktop to the next the two it is between
//! trade size, so the row's width, and with it its place, holds still.

// Pixel sizes and slot counts become each other.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

#[cfg(test)]
mod tests;

use crate::geom::{Point, Rectangle, Size};

/// How much larger the desktop in front is drawn than the others, along
/// each side.
pub const FRONT_SCALE: f32 = 1.4;
/// The widest a desktop behind the front one is, as a share of the
/// area's width.
const MOST_SHARE: f32 = 0.28;
/// The narrowest, before the row scrolls instead.
const LEAST_SHARE: f32 = 0.12;
/// The widest any thumbnail is in pixels: the atlas they are kept in.
const MOST_PIXELS: f32 = crate::text::Atlas::WIDTH as f32;
/// The `+` card's width, as a share of a desktop behind the front's.
const NEW_SHARE: f32 = 0.4;
/// Room kept at each end of the row, and between two slots, as a share
/// of the area's width, at least [`LEAST_GAP`] pixels.
const GAP_SHARE: f32 = 0.025;
const LEAST_GAP: f32 = 12.0;

/// What a point of the overview is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// The thumbnail of the desktop at this index
    Desktop(usize),
    /// The `+` card, which adds a desktop
    New,
}

/// The row as laid out: a rectangle per desktop, the `+` card, and the
/// pixel sizes thumbnails are drawn at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub slots: Vec<Rectangle>,
    pub new: Rectangle,
    /// A desktop behind the front one's thumbnail width and height, in
    /// whole pixels
    pub thumb: (u32, u32),
    /// The desktop in front's, [`FRONT_SCALE`] times larger
    pub front_thumb: (u32, u32),
    /// Pixels from one slot's left edge to the next one's, between two
    /// desktops behind the front: how far a drag pulls to step one
    pub pitch: f32,
    /// Room under the slots, for each desktop's number
    pub label: f32,
    /// What it was laid out for: the area, the count, the front and the
    /// label's height
    laid_for: Option<(Rectangle, usize, f32, f32)>,
}

/// The sizes a row is drawn at.
#[derive(Debug, Clone, Copy)]
struct Sizes {
    /// A desktop behind the front one
    small: Size,
    /// The desktop in front
    big: Size,
    gap: f32,
    new_width: f32,
}

impl Sizes {
    /// The sizes for `count` desktops in `area`, a `label` tall line under
    /// each: as large as fits, the front one [`FRONT_SCALE`] times the
    /// others, none wider than the atlas.
    fn of(area: Rectangle, count: usize, label: f32) -> Self {
        let n = count.max(1) as f32;
        let gap = (area.width * GAP_SHARE).max(LEAST_GAP).round();
        let room = (area.width - 2.0 * gap).max(1.0);
        let fitted = (room - n * gap) / (n + (FRONT_SCALE - 1.0) + NEW_SHARE);
        let most = (area.width * MOST_SHARE).min(MOST_PIXELS / FRONT_SCALE);
        let least = (area.width * LEAST_SHARE).min(most);
        let aspect = (area.width / area.height.max(1.0)).max(0.01);
        // The front one and its number fit between the bar and the bottom.
        let tall = ((area.height - label - 2.0 * gap) * aspect / FRONT_SCALE).max(1.0);
        let width = fitted.clamp(least, most).min(tall).max(8.0).floor();
        let big_width = (width * FRONT_SCALE).floor();
        let height_of = |width: f32| (width / aspect).round().max(1.0);
        Self {
            small: Size::new(width, height_of(width)),
            big: Size::new(big_width, height_of(big_width)),
            gap,
            new_width: (width * NEW_SHARE).round(),
        }
    }

    /// The size of the slot at `index` with the front at `front`: the
    /// front's size there, the others' a slot or more away, and in
    /// between for the two a fractional front is between.
    fn slot(&self, index: usize, front: f32) -> Size {
        let weight = (1.0 - (index as f32 - front).abs()).max(0.0);
        let mix = |small: f32, big: f32| (small + (big - small) * weight).round();
        Size::new(
            mix(self.small.width, self.big.width),
            mix(self.small.height, self.big.height),
        )
    }
}

fn whole_pixels(size: Size) -> (u32, u32) {
    (size.width as u32, size.height as u32)
}

impl Row {
    /// The row of `count` desktops in `area`, a `label` tall line under
    /// each, the desktop at `front` (fractional while it glides) drawn
    /// larger and, when the row is wider than `area`, scrolled into view.
    #[cfg(test)]
    pub fn of(area: Rectangle, count: usize, front: f32, label: f32) -> Self {
        let mut row = Self::default();
        row.lay_out(area, count, front, label);
        row
    }

    /// Lay the row out as [`Row::of`] does, in the room it has, unless it
    /// is laid out for these already.
    pub fn lay_out(&mut self, area: Rectangle, count: usize, front: f32, label: f32) {
        let key = (area, count, front, label);
        if self.laid_for == Some(key) {
            return;
        }
        self.laid_for = Some(key);
        let sizes = Sizes::of(area, count, label);
        let whole = self.line_up(&sizes, count, front);
        let left = self.left_edge(area, whole, front, sizes.gap);
        let middle = area.y + (area.height - label) / 2.0;
        let top = |height: f32| (middle - height / 2.0).round();
        for slot in &mut self.slots {
            slot.x = (slot.x + left).round();
            slot.y = top(slot.height);
        }
        let new_x = (left + whole - sizes.new_width).round();
        self.new = Rectangle::new(
            Point::new(new_x, top(sizes.small.height)),
            Size::new(sizes.new_width, sizes.small.height),
        );
        self.thumb = whole_pixels(sizes.small);
        self.front_thumb = whole_pixels(sizes.big);
        self.pitch = sizes.small.width + sizes.gap;
        self.label = label;
    }

    /// Put a slot per desktop in the row, left edges from 0, a gap apart.
    /// How wide the row is with the `+` card at its end.
    fn line_up(&mut self, sizes: &Sizes, count: usize, front: f32) -> f32 {
        self.slots.clear();
        let mut x = 0.0;
        for index in 0..count {
            let size = sizes.slot(index, front);
            self.slots.push(Rectangle::new(Point::new(x, 0.0), size));
            x += size.width + sizes.gap;
        }
        x + sizes.new_width
    }

    /// Where the row's left edge goes in `area`, the row `whole` wide:
    /// centred when it fits between the end gaps, else scrolled so the
    /// front's slot is in the middle, stopping at the row's ends.
    fn left_edge(&self, area: Rectangle, whole: f32, front: f32, gap: f32) -> f32 {
        let room = (area.width - 2.0 * gap).max(1.0);
        if whole <= room {
            return area.x + (area.width - whole) / 2.0;
        }
        let centre = |index: usize| self.slots.get(index).map(Rectangle::center_x);
        let below = front.max(0.0).floor();
        let near = centre(below as usize).unwrap_or(0.0);
        let next = centre(below as usize + 1).unwrap_or(near);
        let at = near + (next - near) * (front - below);
        let centred = area.center_x() - at;
        centred.clamp(area.x + gap - (whole - room), area.x + gap)
    }

    /// The slot of the desktop at `front`, where the live desktop shrinks
    /// into and grows out of.
    pub fn anchor(&self, front: usize) -> Option<Rectangle> {
        self.slots.get(front).copied()
    }

    /// What `at` is over: a desktop's thumbnail or its number under it,
    /// the `+` card, or nothing.
    pub fn hit(&self, at: Point) -> Option<Spot> {
        let with_label = |rect: &Rectangle| Rectangle {
            height: rect.height + self.label,
            ..*rect
        };
        self.slots
            .iter()
            .position(|rect| with_label(rect).contains(at))
            .map(Spot::Desktop)
            .or_else(|| self.new.contains(at).then_some(Spot::New))
    }
}
