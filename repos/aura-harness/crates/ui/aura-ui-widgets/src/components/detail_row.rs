//! The second row of a two-row list item: what is said about the item
//! named on the row above, in the list's second tier, on the same fill.
//! A channel's MEMBERS draws what each member is doing on it, and HISTORY
//! when and where each message went, so both read the same way.
//!
//! ```text
//!  @  rust-engineer             RE36     list_row / tree_row
//!     Fix parser escapes                 detail_row
//!     └── subagent              SB12
//!     │   Write the escape tests         detail_row under guides
//! ```

use super::list_row::{as_content, truncate_record_info, ROW_INSET};
use crate::animation::AURA_WIDTH;
use crate::themes::Theme;
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

/// A row `width` columns wide: the row's inset, `guides` (the tree lines
/// running on under the row above, in `faint`), then `text` where the
/// name above starts, cut to fit, on `bg`. The text is the list's second
/// tier whatever `style` says, unless `style` is a failure, the accent,
/// or on the selection fill, which keep their color. The row keeps its
/// blanks at the right end, as the name's row does.
pub fn detail_row<'a>(
    width: usize,
    guides: &str,
    text: &str,
    (bg, style): (Option<Color>, Style),
    theme: &Theme,
) -> Line<'a> {
    let fill = bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    let lead = format!("{:ROW_INSET$}{guides}{}", "", " ".repeat(AURA_WIDTH + 1));
    let lead_width = lead.width();
    let text = truncate_record_info(text, width.saturating_sub(lead_width + ROW_INSET));
    let padding = width.saturating_sub(lead_width + text.width());
    Line::from(vec![
        Span::styled(lead, fill.fg(theme.colors.faint)),
        Span::styled(text, second_tier(theme, fill.patch(style))),
        Span::styled(" ".repeat(padding), fill),
    ])
}

/// `style` in the list's second tier, `list_secondary`, set in the
/// content face; a failure, the accent, or text on the selection fill
/// keeps its color.
fn second_tier(theme: &Theme, style: Style) -> Style {
    let colors = &theme.colors;
    let selected = style.fg == Some(colors.on_selection) && style.bg == Some(colors.selection);
    let status = style
        .fg
        .is_some_and(|fg| fg == colors.error || fg == colors.success);
    if selected || status {
        as_content(theme, style)
    } else {
        as_content(theme, style.fg(colors.list_secondary))
    }
}

#[cfg(test)]
mod tests {
    use super::super::list_row::CellStyle;
    use super::*;
    use crate::components::{list_row, StatusIcon};

    fn text(line: &Line<'_>) -> String {
        line.spans.iter().map(|span| &*span.content).collect()
    }

    fn plain(theme: &Theme) -> CellStyle {
        crate::components::cell_style(
            theme,
            crate::components::CellState::Normal,
            Style::default().fg(theme.colors.foreground),
        )
    }

    #[test]
    fn the_detail_starts_under_the_name_and_fills_the_row() {
        let theme = Theme::default();
        let name = list_row(
            24,
            0,
            StatusIcon::new("@", theme.colors.muted),
            "coder",
            plain(&theme),
            None,
        );
        let detail = detail_row(
            24,
            "",
            "Fix the parser",
            (None, Style::default().fg(theme.colors.muted)),
            &theme,
        );
        let (name, detail) = (text(&name), text(&detail));
        assert_eq!(
            name.find("coder"),
            detail.find("Fix"),
            "{name:?} {detail:?}"
        );
        assert_eq!(detail.width(), 24);
    }

    #[test]
    fn a_long_detail_is_cut_and_the_fill_runs_the_whole_row() {
        let theme = Theme::default();
        let bg = Some(theme.colors.selection);
        let line = detail_row(
            16,
            "│ ",
            "Write the escape tests",
            (bg, Style::default()),
            &theme,
        );
        assert!(text(&line).contains('…'), "{:?}", text(&line));
        assert_eq!(text(&line).width(), 16);
        assert!(line.spans.iter().all(|span| span.style.bg == bg));
        assert_eq!(
            line.spans[0].style.fg,
            Some(theme.colors.faint),
            "the guides"
        );
    }

    #[test]
    fn the_detail_is_the_second_tier_unless_it_tells_a_status_or_is_selected() {
        let theme = Theme::default();
        let colors = &theme.colors;
        let fg = |bg: Option<Color>, fg: Color| {
            let line = detail_row(
                24,
                "",
                "Fix the parser",
                (bg, Style::default().fg(fg)),
                &theme,
            );
            line.spans[1].style.fg
        };
        for given in [colors.text, colors.foreground, colors.muted] {
            assert_eq!(fg(None, given), Some(colors.list_secondary), "{given:?}");
        }
        assert_eq!(fg(None, colors.error), Some(colors.error));
        assert_eq!(fg(None, colors.success), Some(colors.success));
        assert_eq!(
            fg(Some(colors.selection), colors.on_selection),
            Some(colors.on_selection)
        );
        assert_ne!(colors.list_secondary, colors.list_primary);
    }
}
