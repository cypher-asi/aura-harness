//! Where the overview puts each desktop: one row of thumbnails across
//! the part of the window under the tab bar, a narrower `+` card at its
//! end, centred when it fits and scrolled to the desktop in front when
//! it doesn't.

// Pixel sizes and slot counts become each other.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::geom::{Point, Rectangle, Size};

/// The widest a thumbnail is, as a share of the area's width.
const MOST_SHARE: f32 = 0.28;
/// The narrowest, before the row scrolls instead.
const LEAST_SHARE: f32 = 0.12;
/// The widest in pixels: the atlas the thumbnails are kept in.
const MOST_PIXELS: f32 = crate::text::Atlas::WIDTH as f32;
/// The `+` card's width, as a share of a thumbnail's.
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
/// pixel size every thumbnail is drawn at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub slots: Vec<Rectangle>,
    pub new: Rectangle,
    /// Thumbnail width and height, in whole pixels
    pub thumb: (u32, u32),
    /// Pixels from one slot's left edge to the next one's
    pub pitch: f32,
    /// Room under the slots, for each desktop's number
    pub label: f32,
    /// What it was laid out for: the area, the count, the front and the
    /// label's height
    laid_for: Option<(Rectangle, usize, f32, f32)>,
}

impl Row {
    /// The row of `count` desktops in `area`, a `label` tall line under
    /// each, scrolled so the desktop at `front` (fractional while the
    /// highlight glides) is in view when the row is wider than `area`.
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
        let n = count.max(1) as f32;
        let gap = (area.width * GAP_SHARE).max(LEAST_GAP).round();
        let room = (area.width - 2.0 * gap).max(1.0);
        let fitted = (room - n * gap) / (n + NEW_SHARE);
        let most = (area.width * MOST_SHARE).min(MOST_PIXELS);
        let least = (area.width * LEAST_SHARE).min(most);
        let aspect = area.width / area.height.max(1.0);
        let tall = ((area.height - label - 2.0 * gap) * aspect).max(1.0);
        let width = fitted.clamp(least, most).min(tall).max(8.0).floor();
        let height = (width / aspect.max(0.01)).round().max(1.0);
        let new_width = (width * NEW_SHARE).round();
        let pitch = width + gap;
        let whole = n * pitch + new_width;
        let left = if whole <= room {
            area.x + (area.width - whole) / 2.0
        } else {
            let centred = area.center_x() - (front * pitch + width / 2.0);
            centred.clamp(area.x + gap - (whole - room), area.x + gap)
        };
        let top = (area.y + (area.height - height - label) / 2.0).round();
        let slot =
            |x: f32, w: f32| Rectangle::new(Point::new(x.round(), top), Size::new(w, height));
        self.slots.clear();
        self.slots
            .extend((0..count).map(|index| slot(left + index as f32 * pitch, width)));
        self.new = slot(left + n * pitch, new_width);
        self.thumb = (width as u32, height as u32);
        self.pitch = pitch;
        self.label = label;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(0.0, 40.0), Size::new(width, height))
    }

    fn end(rect: Rectangle) -> f32 {
        rect.x + rect.width
    }

    #[test]
    fn a_row_that_fits_is_centred_with_the_plus_card_last() {
        let area = area(1320.0, 820.0);
        let row = Row::of(area, 3, 0.0, 20.0);
        assert_eq!(row.slots.len(), 3);
        let left = row.slots[0].x - area.x;
        let right = end(area) - end(row.new);
        assert!((left - right).abs() <= 1.5, "{left} {right}");
        for pair in row.slots.windows(2) {
            assert!(pair[1].x > end(pair[0]), "slots don't touch");
        }
        assert!(row.new.x > end(row.slots[2]));
        assert!(row.new.width < row.slots[0].width);
        let (w, h) = row.thumb;
        assert!(w as f32 <= 1320.0 * MOST_SHARE);
        let aspect = (w as f32 / h as f32) / (1320.0 / 820.0);
        assert!((aspect - 1.0).abs() < 0.02, "the desktop's shape");
        let middle = row.slots[0].y + (h as f32 + row.label) / 2.0;
        assert!((middle - area.center_y()).abs() <= 1.0);
    }

    #[test]
    fn a_row_too_wide_scrolls_to_the_front_desktop() {
        let area = area(1000.0, 700.0);
        let first = Row::of(area, 12, 0.0, 20.0);
        assert!(first.slots[0].x >= area.x, "starts at the left end");
        assert!(end(first.new) > end(area), "runs past the right end");
        assert_eq!(first.thumb.0, (1000.0 * LEAST_SHARE) as u32);

        let middle = Row::of(area, 12, 6.0, 20.0);
        let slot = middle.slots[6];
        assert!((slot.center_x() - area.center_x()).abs() <= 1.0);

        let last = Row::of(area, 12, 11.0, 20.0);
        assert!(end(last.new) <= end(area), "the + card in view");
        assert!(last.slots[11].x > area.x);
    }

    #[test]
    fn thumbnails_stay_within_the_atlas_on_a_wide_display() {
        let row = Row::of(area(5120.0, 2800.0), 2, 0.0, 40.0);
        assert!(row.thumb.0 as f32 <= MOST_PIXELS);
        let row = Row::of(area(300.0, 60.0), 4, 0.0, 20.0);
        assert!(row.thumb.0 >= 8 && row.thumb.1 >= 1, "{row:?}");
    }

    #[test]
    fn points_hit_the_desktop_or_card_they_are_over() {
        let row = Row::of(area(1320.0, 820.0), 3, 0.0, 20.0);
        let centre = |rect: Rectangle| Point::new(rect.center_x(), rect.center_y());
        assert_eq!(row.hit(centre(row.slots[1])), Some(Spot::Desktop(1)));
        let under = Point::new(row.slots[2].center_x(), end_y(row.slots[2]) + 5.0);
        assert_eq!(row.hit(under), Some(Spot::Desktop(2)), "its number");
        assert_eq!(row.hit(centre(row.new)), Some(Spot::New));
        let between = Point::new(end(row.slots[0]) + 2.0, row.slots[0].center_y());
        assert_eq!(row.hit(between), None);
        assert_eq!(row.hit(Point::new(5.0, 45.0)), None, "the backdrop");
    }

    fn end_y(rect: Rectangle) -> f32 {
        rect.y + rect.height
    }

    #[test]
    fn laying_out_again_keeps_the_room_and_follows_what_changed() {
        let area = area(1000.0, 700.0);
        let mut row = Row::of(area, 12, 0.0, 20.0);
        let room = row.slots.as_ptr();
        row.lay_out(area, 12, 0.0, 20.0);
        assert_eq!(row, Row::of(area, 12, 0.0, 20.0), "the same for the same");
        row.lay_out(area, 12, 6.0, 20.0);
        assert_eq!(row, Row::of(area, 12, 6.0, 20.0), "scrolled with the front");
        row.lay_out(area, 3, 1.0, 20.0);
        assert_eq!(row, Row::of(area, 3, 1.0, 20.0), "fewer desktops");
        assert_eq!(row.slots.as_ptr(), room, "in the same room");
    }
}
