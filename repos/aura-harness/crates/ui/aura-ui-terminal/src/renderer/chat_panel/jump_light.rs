//! The flash on the block a jump went to (a HISTORY click): its rows on
//! screen in the text selection's colours, the accent behind dark ink,
//! across the chat's body, while `App::chat_flash` lasts
//! (`design::JUMP_FLASH`). Cells can't fade, so the flash is whole until
//! it ends and the next frame draws the rows as they are.
//!
//! Every row of the block is lit, its header, steps and text alike; the
//! cells of its thumbnails keep their own colours, so an image is never
//! recoloured. Their captions, being text, are lit.

use crate::app::ImageHit;
use crate::zui_look::cell_lines;
use crate::Theme;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

/// The block a jump lit: its first row in the whole conversation and how
/// many it takes.
pub(super) type Lit = (usize, usize);

/// Light the rows of `lit` that fall on screen, the chat scrolled to row
/// `start` and `height` rows tall, across `body`, leaving the cells of
/// `images` (their columns counted from `padded`) as they are.
pub(super) fn light_jumped(
    buffer: &mut Buffer,
    (lit, start, images): (Option<Lit>, usize, &[ImageHit]),
    (body, padded, height): (Rect, Rect, usize),
    theme: &Theme,
) {
    let Some((first, rows)) = lit else {
        return;
    };
    let (fill, ink) = theme.colors.text_selection();
    let style = Style::default()
        .bg(fill)
        .fg(ink)
        .remove_modifier(Modifier::DIM);
    for row in first.max(start)..(first + rows).min(start + height) {
        let Ok(y) = u16::try_from(row - start) else {
            continue;
        };
        let area = Rect {
            y: body.y.saturating_add(y),
            height: 1,
            ..body
        }
        .intersection(body);
        for x in area.left()..area.right() {
            if !on_thumbnail(images, (row, x), padded.x) {
                cell_lines::ground(buffer, Rect::new(x, area.y, 1, 1), style);
            }
        }
    }
}

/// Whether screen column `x` of conversation row `row` is a thumbnail's
/// cell, not its caption's.
fn on_thumbnail(images: &[ImageHit], (row, x): (usize, u16), left: u16) -> bool {
    images.iter().any(|hit| {
        let thumb_rows = hit.rows.saturating_sub(1);
        let from = left.saturating_add(hit.x);
        (hit.line..hit.line + thumb_rows).contains(&row)
            && (from..from.saturating_add(hit.width)).contains(&x)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lit_rows_take_the_accent_and_ink_but_a_thumbnail_keeps_its_cells() {
        let theme = Theme::default();
        let body = Rect::new(0, 0, 20, 6);
        let padded = Rect::new(2, 0, 16, 6);
        let mut buffer = Buffer::empty(body);
        let image = Style::default().fg(ratatui::style::Color::Blue);
        buffer.set_style(Rect::new(4, 2, 4, 2), image);
        // A block from row 10 of the chat, 4 rows, scrolled to row 9: a
        // thumbnail of two rows and a caption at columns 2..6 of its text.
        let thumb = ImageHit {
            line: 11,
            rows: 3,
            x: 2,
            width: 4,
            message: 1,
            index: 0,
        };
        light_jumped(
            &mut buffer,
            (Some((10, 4)), 9, &[thumb]),
            (body, padded, 6),
            &theme,
        );
        let (fill, ink) = theme.colors.text_selection();
        let lit = |x: u16, y: u16| (buffer[(x, y)].bg, buffer[(x, y)].fg) == (fill, ink);
        assert!(!lit(0, 0), "the row before the block");
        assert!((0..20).all(|x| lit(x, 1)), "the header row, edge to edge");
        assert!(!lit(5, 2) && !lit(5, 3), "the thumbnail's cells");
        assert_eq!(buffer[(5, 2)].fg, ratatui::style::Color::Blue);
        assert!(lit(3, 2) && lit(8, 3), "beside the thumbnail");
        assert!(lit(5, 4), "its caption");
        assert!(!lit(0, 5), "the row after the block");
    }
}
