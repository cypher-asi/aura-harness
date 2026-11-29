//! The one-row tip under a link to an agent: `RUS207 · rust-engineer ·
//! working`. The chat draws it under an agent code (#175), QUEUE under an
//! entry's agent; both through [`draw_link_tip`], so it looks the same.

use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// Draw `label` in a one-row box under the link starting at screen cell
/// (`x`, `row`), or over it when `row` is the last row of `bounds`, kept
/// inside `bounds`. Nothing is drawn when neither row is free.
pub(in crate::renderer) fn draw_link_tip(
    buffer: &mut Buffer,
    label: &str,
    (x, row): (u16, u16),
    bounds: Rect,
    theme: &Theme,
) {
    let y = if row.saturating_add(1) < bounds.bottom() {
        row + 1
    } else if row > bounds.y {
        row - 1
    } else {
        return;
    };
    let text = format!(" {label} ");
    let width = u16::try_from(display_width(&text))
        .unwrap_or(u16::MAX)
        .min(bounds.width);
    let x = x.min(bounds.right().saturating_sub(width));
    let tip = Rect::new(x, y, width, 1);
    let style = Style::default()
        .bg(theme.colors.surface_hover)
        .fg(theme.colors.foreground);
    buffer.set_style(tip, style);
    buffer.set_stringn(tip.x, tip.y, &text, usize::from(width), style);
}
