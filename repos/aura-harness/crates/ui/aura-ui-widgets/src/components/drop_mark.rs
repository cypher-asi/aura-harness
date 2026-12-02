//! Where a dragged list item goes, drawn on the list's own lines: a rule
//! across a gap row between two blocks, or an underline along the row
//! just above the drop edge, in the accent; and the rail beside the rows
//! a drag lights. Every list that reorders (PROJECTS, CHANNELS) draws its
//! drop with these, so a drop reads the same everywhere.

use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

/// Draw the drop line in `color` on `line`, list row `row_index`, when it
/// goes there.
pub fn mark_drop(
    line: &mut Line<'_>,
    drop_line: Option<DropLine>,
    row_index: usize,
    width: usize,
    color: Color,
) {
    match drop_line {
        Some(DropLine::Rule(at)) if at == row_index => {
            *line = drop_rule(width, color);
        }
        Some(DropLine::Under(at)) if at == row_index => {
            underline(line, color);
        }
        _ => {}
    }
}

/// How the edge a drag's rows go to is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropLine {
    /// A rule across this blank row, between two groups of a list
    Rule(usize),
    /// An underline along this row, the one just above the edge
    Under(usize),
}

/// A horizontal rule `width` columns wide, padded like the list's rows.
fn drop_rule(width: usize, color: Color) -> Line<'static> {
    let rule = DROP_RULE.repeat(width.saturating_sub(2));
    Line::from(vec![
        Span::raw(" "),
        Span::styled(rule, Style::default().fg(color)),
        Span::raw(" "),
    ])
}

/// Underline all of `line` in `color`, keeping its text colors.
fn underline(line: &mut Line<'_>, color: Color) {
    for span in &mut line.spans {
        span.style = span
            .style
            .add_modifier(Modifier::UNDERLINED)
            .underline_color(color);
    }
}

/// Glyph of the rule drawn where a dragged item goes.
const DROP_RULE: &str = "─";

/// Glyph of the rail beside a drag's hit area.
pub const DROP_RAIL: &str = "▎";

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line<'_>) -> String {
        line.spans.iter().map(|span| &*span.content).collect()
    }

    #[test]
    fn a_rule_replaces_its_row_and_an_underline_keeps_the_text() {
        let mut gap = Line::default();
        mark_drop(&mut gap, Some(DropLine::Rule(2)), 2, 8, Color::Cyan);
        assert_eq!(text(&gap), format!(" {} ", DROP_RULE.repeat(6)));
        let mut row = Line::from("zode");
        mark_drop(&mut row, Some(DropLine::Under(3)), 3, 8, Color::Cyan);
        assert_eq!(text(&row), "zode");
        assert!(row.spans[0]
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED));
        assert_eq!(row.spans[0].style.underline_color, Some(Color::Cyan));
        let mut other = Line::from("docs");
        mark_drop(&mut other, Some(DropLine::Under(3)), 4, 8, Color::Cyan);
        assert!(!other.spans[0]
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED));
    }
}
