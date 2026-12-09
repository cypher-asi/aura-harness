//! Fonts and cell metrics.
//!
//! The screen is a grid of Geist Mono cells, like a terminal. Every cell
//! is 0.6 em wide (Geist Mono's advance) and 1.3 em tall (its ascender
//! plus descender). The chat's prose, what the user and the agent write
//! to each other, is set in Inter, proportionally; code, files, tool
//! output, thinking and the rest of the UI stay on the monospace grid.
//! `AURA_DESKTOP_MONO_FONT` and `AURA_DESKTOP_SANS_FONT` name other
//! installed families, `AURA_DESKTOP_FONT_FILES` loads extra font files
//! (separated like `PATH`) and `AURA_DESKTOP_FONT_SIZE` sets the size.

use crate::geom::Size;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Font size the window opens with.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;
pub const MIN_FONT_SIZE: f32 = 8.0;
pub const MAX_FONT_SIZE: f32 = 40.0;
/// Horizontal advance of one Geist Mono cell, in ems.
const ADVANCE_EM: f32 = 0.6;
/// Line height of one row, in ems.
const LINE_EM: f32 = 1.3;
/// Room each list item gets beyond its rows, in rows: lists read better a
/// little looser than the grid. A single-line row is 1.5 rows tall, a
/// two-line item (a channel's MEMBERS, HISTORY, BENCH) 2.5, the same gap
/// between any two items (see `aura_ui_terminal::ListPitch`). The one
/// setting to tune list spacing by.
const LIST_ITEM_GAP_EM: f32 = 0.5;
/// Size of the chat's prose relative to the grid's font size. Prose reads
/// a step larger than the code beside it, like body text in a chat app,
/// while still fitting the grid's rows.
const PROSE_EM: f32 = 1.1;
/// How far the background of inline code in the prose reaches above and
/// below the baseline, in ems of the grid's font: a little past Geist
/// Mono's brackets (0.75 em up) and descenders (0.16 em down), so it hugs
/// the code rather than filling the row.
const CODE_ABOVE_EM: f32 = 0.85;
const CODE_BELOW_EM: f32 = 0.26;
/// Room the chat's inline code box leaves above the code's capitals and
/// below its baseline at [`DEFAULT_FONT_SIZE`], in pixels: the user asked
/// for more room around `inline code` than a box hugging the glyphs.
const CODE_PAD_PX: f32 = 4.0;
/// Room the box leaves left and right of the code at the default size.
const CODE_SIDE_PX: f32 = 2.0;
/// Geist Mono's cap height (710 of 1000 units), where the box's top
/// padding is measured from.
const MONO_CAP_EM: f32 = 0.71;

const BUNDLED: [&[u8]; 7] = [
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/Inter-BoldItalic.ttf"),
];

/// The family named by the environment variable `var`, else `default`.
fn named(var: &str, default: &'static str) -> &'static str {
    match std::env::var(var) {
        Ok(name) if !name.trim().is_empty() => Box::leak(name.trim().to_owned().into()),
        _ => default,
    }
}

/// The family of the grid's monospace face.
pub fn mono_family() -> &'static str {
    static FAMILY: OnceLock<&'static str> = OnceLock::new();
    FAMILY.get_or_init(|| named("AURA_DESKTOP_MONO_FONT", zui::kit::aura::FONT_MONO))
}

/// The family of the proportional face the chat's prose is set in, at its
/// Regular weight. Medium read too heavy beside the monospace grid.
pub fn sans_family() -> &'static str {
    static FAMILY: OnceLock<&'static str> = OnceLock::new();
    FAMILY.get_or_init(|| named("AURA_DESKTOP_SANS_FONT", zui::kit::aura::FONT_SANS))
}

/// Font files to register at startup: the bundled faces, then any listed
/// in `AURA_DESKTOP_FONT_FILES`.
pub fn font_files() -> Vec<Cow<'static, [u8]>> {
    let mut fonts: Vec<Cow<'static, [u8]>> = BUNDLED.iter().map(|b| Cow::Borrowed(*b)).collect();
    if let Some(paths) = std::env::var_os("AURA_DESKTOP_FONT_FILES") {
        for path in std::env::split_paths(&paths) {
            match std::fs::read(&path) {
                Ok(bytes) => fonts.push(Cow::Owned(bytes)),
                Err(e) => {
                    tracing::warn!(path = %path.display(), error = %e, "font file not loaded");
                }
            }
        }
    }
    fonts
}

/// Font size from `AURA_DESKTOP_FONT_SIZE`, else the default.
pub fn initial_font_size() -> f32 {
    std::env::var("AURA_DESKTOP_FONT_SIZE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .map_or(DEFAULT_FONT_SIZE, |s| s.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE))
}

/// Size of one cell at `font_size`. Rows are whole pixels so lines and
/// box borders land on the pixel grid.
pub fn cell_size(font_size: f32) -> Size {
    Size::new(font_size * ADVANCE_EM, (font_size * LINE_EM).round())
}

/// The room each list item gets beyond its rows when a cell is
/// `cell_height` pixels tall, on whole pixels.
pub fn list_item_gap(cell_height: f32) -> f32 {
    (cell_height * LIST_ITEM_GAP_EM).round()
}

/// Size the chat's prose is set at when the grid is at `font_size`.
pub fn prose_size(font_size: f32) -> f32 {
    font_size * PROSE_EM
}

/// How far the background of inline code reaches above and below the
/// baseline when the grid is at `font_size`.
pub fn code_reach(font_size: f32) -> (f32, f32) {
    (font_size * CODE_ABOVE_EM, font_size * CODE_BELOW_EM)
}

/// How far the native chat's inline code box reaches from the code's
/// baseline when the grid is at `font_size`: above it (the capitals
/// plus the padding), below it (the padding, which descenders sit in)
/// and past each side, in pixels. The code is set at the prose size.
pub fn inline_code_box(font_size: f32) -> (f32, f32, f32) {
    let scale = font_size / DEFAULT_FONT_SIZE;
    let pad = CODE_PAD_PX * scale;
    let above = MONO_CAP_EM * prose_size(font_size) + pad;
    (above, pad, CODE_SIDE_PX * scale)
}

/// The line height of the chat's message prose at `font_size`, in whole
/// pixels: the grid's row, or the least that keeps inline code boxes on
/// adjacent lines a pixel apart. A box's edges round to whole pixels on
/// their own, so it is at most `ceil` of its height tall.
pub fn chat_line(font_size: f32) -> f32 {
    let (above, below, _) = inline_code_box(font_size);
    cell_size(font_size)
        .height
        .max((above + below).ceil() + 1.0)
}

/// How thick an underline is when the grid is at `font_size`, in whole
/// pixels: one at the default size, so the grid's underlines and the
/// chat's match.
pub fn underline_thickness(font_size: f32) -> f32 {
    (font_size / DEFAULT_FONT_SIZE).round().max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_code_has_four_pixels_of_room_at_the_default_size() {
        let (above, below, side) = inline_code_box(DEFAULT_FONT_SIZE);
        let caps = MONO_CAP_EM * prose_size(DEFAULT_FONT_SIZE);
        assert!((above - caps - 4.0).abs() < 1e-4, "{above}");
        assert!((below - 4.0).abs() < 1e-4, "{below}");
        assert!((side - 2.0).abs() < 1e-4, "{side}");
        assert_eq!(
            chat_line(DEFAULT_FONT_SIZE),
            20.0,
            "two pixels past the row"
        );
    }

    #[test]
    fn the_padding_scales_with_the_font_size() {
        let (_, small, _) = inline_code_box(DEFAULT_FONT_SIZE);
        let (_, large, _) = inline_code_box(DEFAULT_FONT_SIZE * 2.0);
        assert!((large - small * 2.0).abs() < 1e-4, "{small} {large}");
    }

    #[test]
    fn boxes_on_adjacent_lines_never_touch_and_the_line_grows_no_more() {
        let mut size = MIN_FONT_SIZE;
        while size <= MAX_FONT_SIZE {
            let (above, below, _) = inline_code_box(size);
            let line = chat_line(size);
            assert_eq!(line, line.round(), "whole pixels at {size}");
            assert!(line - (above + below).ceil() >= 1.0, "a gap at {size}");
            let row = cell_size(size).height;
            assert!(
                line == row || line - (above + below).ceil() < 2.0,
                "no more than needed at {size}"
            );
            size += 0.5;
        }
    }
}
