//! The header over the first block of a group of messages from one
//! sender, as a chat app draws it: the sender's avatar in the gutter left
//! of the text, top-aligned with a line naming them in bold, and the time
//! after the name, smaller and grey, on the same baseline. The block's
//! text starts on the line under the name, at its left edge.
//!
//! Agents have no pictures, so an avatar is a rounded square of a colour
//! picked from the sender's name, carrying their initial; the user's is
//! the theme's accent.

use super::block::{Cursor, Pen};
use super::look::{plain, SANS};
use crate::scene::Quad;
use crate::text::{Face, Family, RichMetrics};
use chrono::{DateTime, Datelike, FixedOffset, Local};

/// The time's size against the prose's.
const TIME_EM: f32 = 0.8;
/// The initial's size against the avatar's side.
const INITIAL_SHARE: f32 = 0.45;
/// How far a capital's middle sits above its baseline, in its em.
const CAP_MIDDLE_EM: f32 = 0.36;
/// The avatar's corner radius against its side.
const RADIUS_SHARE: f32 = 0.22;
/// The avatar's side in lines of prose.
const AVATAR_LINES: f32 = 2.0;

/// The bold prose face the name is set in.
const BOLD: Face = Face {
    family: Family::Sans,
    bold: true,
    italic: false,
};

/// What the initial is set in, on an agent's avatar.
const INK: [u8; 4] = [255, 255, 255, 255];

/// The colours agents' avatars are picked from: mid tones the white
/// initial reads on, on a light theme and a dark one.
const AVATAR_COLORS: [[u8; 4]; 8] = [
    [0x4a, 0x7f, 0xd1, 0xff],
    [0x2e, 0x9e, 0x8f, 0xff],
    [0xc2, 0x6b, 0x3a, 0xff],
    [0x8e, 0x5c, 0xc9, 0xff],
    [0xc9, 0x4f, 0x7c, 0xff],
    [0x5b, 0x8c, 0x3e, 0xff],
    [0x3e, 0x8e, 0xb8, 0xff],
    [0xb0, 0x8a, 0x2e, 0xff],
];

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
    /// their avatar: the name is part 0 and the time part 1.
    pub(super) fn header(&mut self, sender: &str, at_ms: Option<u64>, user: bool) {
        let top = self.y;
        let colors = self.pen.colors;
        let unwrapped = self.pen.space.prose(f32::INFINITY);
        let name = self.lay(0, &[plain(sender, BOLD, colors.text)], unwrapped);
        let height = self.write(&name, 0.0, Some(0));
        self.trim_last_spot(name.width);
        let label = at_ms.and_then(|at_ms| time_label(at_ms, &Local::now().fixed_offset()));
        if let Some(label) = label {
            let metrics = RichMetrics {
                size: self.pen.space.prose * TIME_EM,
                ..unwrapped
            };
            let time = self.lay(1, &[plain(&label, SANS, colors.muted)], metrics);
            self.y = top + baseline(&name) - baseline(&time);
            self.write(&time, name.width + self.pen.space.cell_w, Some(1));
            self.trim_last_spot(time.width);
        }
        self.avatar(top, sender, user);
        self.y = top + height;
    }

    /// The last spot made ends where its text does, as a list mark's.
    fn trim_last_spot(&mut self, width: f32) {
        if let Some(spot) = self.spots.last_mut() {
            spot.rect[2] = spot.rect[0] + width;
        }
    }

    /// `sender`'s avatar in the gutter, its top at `top`: a rounded
    /// square with their initial in the middle.
    fn avatar(&mut self, top: f32, sender: &str, user: bool) {
        let side = self.pen.avatar_side();
        if side <= 0.0 {
            return;
        }
        let colors = self.pen.colors;
        let (fill, ink) = if user {
            (colors.accent, colors.selected_text)
        } else {
            (avatar_color(sender), INK)
        };
        let x0 = self.pen.left - self.pen.gutter;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let radius = (side * RADIUS_SHARE).round().clamp(0.0, 255.0) as u8;
        let square = Quad::solid(x0, top, x0 + side, top + side, fill);
        self.out
            .under
            .extend(square.map(|quad| quad.rounded(radius)));
        let Some(initial) = initial(sender) else {
            return;
        };
        let size = side * INITIAL_SHARE;
        let metrics = RichMetrics {
            size,
            line_height: size * 1.3,
            width: f32::INFINITY,
        };
        let face = Face { bold: true, ..SANS };
        let letter = self.lay(2, &[plain(&initial, face, ink)], metrics);
        let x = -self.pen.gutter + (side - letter.width) / 2.0;
        self.y = top + side / 2.0 + size * CAP_MIDDLE_EM - baseline(&letter);
        self.write(&letter, x, None);
    }
}

/// From the top of `layout` to its first line's baseline.
fn baseline(layout: &crate::text::RichLayout) -> f32 {
    layout.lines.first().map_or(0.0, |line| line.baseline)
}

/// The letter on `sender`'s avatar: their first letter or digit,
/// upper-cased.
pub(super) fn initial(sender: &str) -> Option<String> {
    let first = sender.chars().find(|c| c.is_alphanumeric())?;
    Some(first.to_uppercase().collect())
}

/// The colour of `sender`'s avatar, the same for every block of theirs
/// and for a post of theirs that answers another (`RE36 ↩`).
pub(super) fn avatar_color(sender: &str) -> [u8; 4] {
    let name = sender.trim_end_matches('\u{21a9}').trim_end();
    // FNV-1a: stable from run to run, unlike the standard hasher.
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let index = usize::try_from(hash % AVATAR_COLORS.len() as u64).unwrap_or(0);
    AVATAR_COLORS[index]
}

/// When a message sent at `at_ms` was sent, as its header reads at
/// `now`, in `now`'s time zone: `12:58 PM` today, `Nov 26, 12:58 PM`
/// another day this year, `Nov 26 2023, 12:58 PM` before.
pub(super) fn time_label(at_ms: u64, now: &DateTime<FixedOffset>) -> Option<String> {
    let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?;
    let at = at.with_timezone(&now.timezone());
    let format = if at.date_naive() == now.date_naive() {
        "%-I:%M %p"
    } else if at.year() == now.year() {
        "%b %-d, %-I:%M %p"
    } else {
        "%b %-d %Y, %-I:%M %p"
    };
    Some(at.format(format).to_string())
}

/// A header's texts as copying takes them, each with its part and what
/// goes before it: the name, then the time read now after a space.
pub(super) fn header_parts(sender: &str, at_ms: Option<u64>) -> Vec<(usize, String, &'static str)> {
    let now = Local::now().fixed_offset();
    let time = at_ms.and_then(|at_ms| time_label(at_ms, &now));
    let mut parts = vec![(0, sender.to_string(), "")];
    parts.extend(time.map(|time| (1, time, " ")));
    parts
}

#[cfg(test)]
mod tests;
