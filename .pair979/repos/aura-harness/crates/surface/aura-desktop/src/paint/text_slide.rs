//! The status lines sliding up into a new phrase, as the rows they are
//! on are painted.

use aura_ui_terminal::TextSlide;
use ratatui::buffer::Cell;
use std::ops::Range;

/// The status line sliding through `columns` of screen row `y`.
pub(super) fn text_slide<'a>(
    slides: &'a [TextSlide],
    y: u16,
    columns: &Range<usize>,
) -> Option<&'a TextSlide> {
    slides.iter().find(|slide| {
        slide.y == y
            && columns.start < usize::from(slide.x.saturating_add(slide.width))
            && usize::from(slide.x) < columns.end
    })
}

/// `cells` with the sliding line's columns blank, so its resting glyphs
/// are not drawn under the swipe.
pub(super) fn blank_span(cells: &[Cell], slide: &TextSlide) -> Vec<Cell> {
    let mut blank = cells.to_vec();
    let start = usize::from(slide.x).min(blank.len());
    let end = (start + usize::from(slide.width)).min(blank.len());
    for cell in &mut blank[start..end] {
        // A blank in the cell's own look, as a space set over it is.
        let (style, diff_option) = (cell.style(), cell.diff_option);
        *cell = Cell::EMPTY;
        cell.set_style(style);
        cell.diff_option = diff_option;
    }
    blank
}
