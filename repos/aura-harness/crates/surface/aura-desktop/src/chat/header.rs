//! The header over the first block of a group of messages from one
//! author, as a chat app draws it: the author's avatar in the gutter
//! left of the text, top-aligned with a line naming them in the chat's
//! text color, and the time after the name, smaller and in the secondary
//! gray, on the same baseline. The block's text starts on the line under
//! the name, at its left edge. Nothing is bold.
//!
//! The name is link `link` of the block when it names an agent the app
//! can open: the pointer on it underlines it, as any link, and a click
//! opens the agent's chat. The avatar beside it is a spot of its own
//! ([`SpotKind::Avatar`]) that reaches the same link.
//!
//! There are no profile pictures yet, so an avatar is a placeholder: an
//! empty square with a rounded, faint border, the same for every author.

use super::block::{Cursor, Pen};
use super::hits::{Spot, SpotKind};
use super::look::{plain, SANS};
use crate::scene::Quad;
use crate::text::{RichMetrics, RichSpan};
use aura_ui_terminal::components::clock_time;
use chrono::{DateTime, FixedOffset, Local};

/// The time's size against the prose's.
const TIME_EM: f32 = 0.8;
/// The avatar's corner radius against its side.
const RADIUS_SHARE: f32 = 0.22;
/// The avatar's side in lines of prose.
const AVATAR_LINES: f32 = 2.0;
/// The avatar's border, in pixels.
const AVATAR_BORDER: f32 = 1.0;

impl Pen<'_> {
    /// The side of an avatar, in pixels: two lines of prose, kept a cell
    /// clear of the text; 0 with no gutter to draw it in.
    pub(super) fn avatar_side(&self) -> f32 {
        if self.gutter <= 0.0 {
            return 0.0;
        }
        let room = (self.gutter - self.space.cell_w).max(0.0);
        (self.space.line * AVATAR_LINES).min(room).floor()
    }
}

impl Cursor<'_, '_> {
    /// The header naming `sender`, who sent the block at `at_ms`, with
    /// their avatar: the name is part 0 and the time part 1. The name,
    /// and the avatar, are link `link` of the block when it has one.
    pub(super) fn header(&mut self, sender: &str, at_ms: Option<u64>, link: Option<usize>) {
        let top = self.y;
        let colors = self.pen.colors;
        let unwrapped = self.pen.space.prose(f32::INFINITY);
        let span = RichSpan {
            link,
            ..plain(sender, SANS, colors.text)
        };
        let name = self.lay(0, &[span], unwrapped);
        let height = self.write(&name, 0.0, Some(0));
        self.trim_last_spot(name.width);
        if let Some(label) = at_ms.and_then(|at_ms| time_label(at_ms, &now())) {
            let metrics = RichMetrics {
                size: self.pen.space.prose * TIME_EM,
                ..unwrapped
            };
            let time = self.lay(1, &[plain(&label, SANS, colors.muted)], metrics);
            self.y = top + baseline(&name) - baseline(&time);
            self.write(&time, name.width + self.pen.space.cell_w, Some(1));
            self.trim_last_spot(time.width);
        }
        self.avatar(top);
        if let Some(link) = link {
            self.avatar_spot(top, link);
        }
        self.y = top + height;
    }

    /// The avatar's square, its top at `top`, as a spot the pointer
    /// reaches link `link` of the block by.
    fn avatar_spot(&mut self, top: f32, link: usize) {
        let side = self.pen.avatar_side();
        if side <= 0.0 {
            return;
        }
        let x0 = self.pen.left - self.pen.gutter;
        self.spots.push(Spot {
            rect: [x0, top, x0 + side, top + side],
            kind: SpotKind::Avatar { link },
        });
    }

    /// The last spot made ends where its text does, as a list mark's.
    fn trim_last_spot(&mut self, width: f32) {
        if let Some(spot) = self.spots.last_mut() {
            spot.rect[2] = spot.rect[0] + width;
        }
    }

    /// The placeholder avatar in the gutter, its top at `top`: an empty
    /// rounded square, its border in the chat's faint gray, drawn as the
    /// border's color with the background's a border's width inside it.
    fn avatar(&mut self, top: f32) {
        let side = self.pen.avatar_side();
        if side <= 0.0 {
            return;
        }
        let colors = self.pen.colors;
        let x0 = self.pen.left - self.pen.gutter;
        let radius = |side: f32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let radius = (side * RADIUS_SHARE).round().clamp(0.0, 255.0) as u8;
            radius
        };
        let outer = Quad::solid(x0, top, x0 + side, top + side, colors.faint);
        self.out
            .under
            .extend(outer.map(|quad| quad.rounded(radius(side))));
        let (inset, inner_side) = (AVATAR_BORDER, side - 2.0 * AVATAR_BORDER);
        let inner = Quad::solid(
            x0 + inset,
            top + inset,
            x0 + side - inset,
            top + side - inset,
            colors.background,
        );
        self.out
            .under
            .extend(inner.map(|quad| quad.rounded(radius(inner_side))));
    }
}

/// From the top of `layout` to its first line's baseline.
fn baseline(layout: &crate::text::RichLayout) -> f32 {
    layout.lines.first().map_or(0.0, |line| line.baseline)
}

/// The time now, in the local time zone.
fn now() -> DateTime<FixedOffset> {
    Local::now().fixed_offset()
}

/// When a message sent at `at_ms` was sent, as its header reads at
/// `now` ([`clock_time`]): `12:58 PM` today, dated another day.
pub(super) fn time_label(at_ms: u64, now: &DateTime<FixedOffset>) -> Option<String> {
    let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?;
    Some(clock_time(&at.with_timezone(&now.timezone()), now))
}

/// A header's texts as copying takes them, each with its part and what
/// goes before it: the name, then the time read now after a space.
pub(super) fn header_parts(sender: &str, at_ms: Option<u64>) -> Vec<(usize, String, &'static str)> {
    let time = at_ms.and_then(|at_ms| time_label(at_ms, &now()));
    let mut parts = vec![(0, sender.to_string(), "")];
    parts.extend(time.map(|time| (1, time, " ")));
    parts
}

#[cfg(test)]
mod tests;
