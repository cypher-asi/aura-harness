//! The empty screen behind a dialog.

use crate::themes::Theme;
use crate::zui_look::lines;
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// Empty all of `area`: a box in the theme's background colour covering
/// it. Every cell loses its text, colors and modifiers and takes that
/// colour, so nothing drawn before shows through, not even the cells
/// kept blank for an image the terminal draws. The color is set rather
/// than left `Reset`: the desktop draws its bars over blank cells left
/// `Reset`.
pub fn backdrop(buf: &mut Buffer, area: Rect, theme: &Theme) {
    let ground = Style::default().bg(theme.colors.background);
    lines::draw_styled(buf, area, &[], ground);
}
