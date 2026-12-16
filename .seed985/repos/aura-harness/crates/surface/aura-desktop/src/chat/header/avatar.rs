//! An author's avatar as quads: their rule trace
//! (`docs/generative-avatars.md`, **Desktop quads**). A full or pooled
//! tile is a faint rounded border, the ground a pixel inside it and one
//! unrounded square a lit or glowing cell; a bare or solid tile is the
//! ground alone over the whole side, with its cells on it when bare.
//!
//! Quads cannot be clipped, so the layout keeps every square inside the
//! ground's rounded corners ([`Layout`]); nothing is drawn outside the
//! tile.

use crate::chat::look::ChatColors;
use crate::scene::Quad;
use crate::zui_paint;
use aura_ui::avatar::{Avatar, Kind, Layout, Shade, BORDER};

/// The chat color of `shade`: the theme's grays of the same names.
pub(super) const fn color(shade: Shade, colors: &ChatColors) -> [u8; 4] {
    match shade {
        Shade::Background => colors.background,
        Shade::Surface => colors.surface,
        Shade::Faint => colors.faint,
        Shade::Muted => colors.muted,
        Shade::Text => colors.text,
    }
}

/// `pixels` as a length to add to a coordinate.
fn px(pixels: u32) -> f32 {
    f32::from(u16::try_from(pixels).unwrap_or(u16::MAX))
}

/// A corner radius as a quad takes it.
fn corner(radius: u32) -> u8 {
    u8::try_from(radius).unwrap_or(u8::MAX)
}

/// The quads of `avatar` in a tile `side` pixels square, its top-left at
/// `origin`: the border and ground first, then the bits over them.
pub(super) fn quads(
    avatar: &Avatar,
    (x0, y0): (f32, f32),
    side: u32,
    colors: &ChatColors,
) -> Vec<Quad> {
    let layout = Layout::of(side);
    let square = |at: u32, size: u32, shade: Shade| {
        let (left, top) = (x0 + px(at), y0 + px(at));
        zui_paint::rgba_quad(
            [left, top, left + px(size), top + px(size)],
            color(shade, colors),
            0,
        )
    };
    let mut out = Vec::new();
    match layout.kind {
        Kind::Full | Kind::Pooled => {
            out.extend(square(0, side, BORDER).map(|q| q.rounded(corner(layout.radius))));
            let inside = side.saturating_sub(2 * layout.border);
            let ground = square(layout.border, inside, avatar.ground());
            out.extend(ground.map(|q| q.rounded(corner(layout.inner_radius))));
        }
        Kind::Bare => {
            out.extend(square(0, side, avatar.ground()).map(|q| q.rounded(corner(layout.radius))));
        }
        Kind::Solid => {
            out.extend(square(0, side, avatar.solid()).map(|q| q.rounded(corner(layout.radius))));
        }
    }
    for bit in avatar.bits(&layout) {
        let (left, top) = (x0 + px(bit.x), y0 + px(bit.y));
        let shade = avatar.shade(bit.tier);
        out.extend(zui_paint::rgba_quad(
            [left, top, left + px(bit.side), top + px(bit.side)],
            color(shade, colors),
            0,
        ));
    }
    out
}

#[cfg(test)]
pub(super) mod tests;
