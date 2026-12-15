//! The repo/branch and folder block ([`aura_ui::workspace`]) as terminal
//! lines: each row's icon in the icon column, its text after the gap,
//! and its note muted on the line under it, starting under the text.
//!
//! ```text
//! ⎇  cypher-asi/aura-harness
//!    aura/fix-login-rus431
//! 🗀  ~/code/aura-harness
//!    Local
//! ```

use crate::components::truncate_line;
use crate::design::{icon_color, ICON_COLUMNS, ICON_GAP};
use crate::themes::Theme;
use aura_ui::workspace::{WorkspaceBlock, WorkspaceRow};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// Columns before a row's text: the icon column and the gap after it.
pub const WORKSPACE_TEXT_COLUMN: usize = ICON_COLUMNS + ICON_GAP;

/// The lines of `block`, `width` columns at most, its icons as a front
/// end that draws them itself writes them when `hosted`. Text too wide
/// is cut with `…`.
#[must_use]
pub fn workspace_block_lines(
    block: &WorkspaceBlock,
    width: usize,
    hosted: bool,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let room = width.saturating_sub(WORKSPACE_TEXT_COLUMN);
    let mut lines = Vec::with_capacity(block.rows.len() * 2);
    for row in &block.rows {
        lines.push(row_line(row, room, hosted, theme));
        if let Some(note) = &row.note {
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(WORKSPACE_TEXT_COLUMN)),
                Span::styled(
                    truncate_line(note, room),
                    Style::default().fg(theme.colors.muted),
                ),
            ]));
        }
    }
    lines
}

/// A row's icon, padded to the icon column and the gap, then its text.
fn row_line(row: &WorkspaceRow, room: usize, hosted: bool, theme: &Theme) -> Line<'static> {
    let glyph = row.icon.glyph(hosted);
    let pad = WORKSPACE_TEXT_COLUMN.saturating_sub(glyph.width());
    Line::from(vec![
        Span::styled(glyph.to_owned(), Style::default().fg(icon_color(theme))),
        Span::raw(" ".repeat(pad)),
        Span::styled(
            truncate_line(&row.text, room),
            Style::default().fg(theme.colors.list_primary),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::host::PlacementView;
    use aura_ui::icon::Icon;
    use aura_ui::workspace::WorkspaceView;
    use std::path::Path;

    fn block() -> WorkspaceBlock {
        let view = WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some("aura/fix-login-rus431".into()),
            folder: Some("/home/n3o/code/aura-harness".into()),
        };
        WorkspaceBlock::new(&view, PlacementView::Local, Some(Path::new("/home/n3o")))
    }

    fn text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn rows_read_icon_text_then_their_note_under_the_text() {
        let theme = Theme::default();
        let lines = workspace_block_lines(&block(), 60, false, &theme);
        let texts: Vec<String> = lines.iter().map(text).collect();
        let branch = Icon::Branch.fallback();
        let folder = Icon::Folder.fallback();
        let pad = |glyph: &str| " ".repeat(WORKSPACE_TEXT_COLUMN - glyph.width());
        assert_eq!(
            texts,
            vec![
                format!("{branch}{}cypher-asi/aura-harness", pad(branch)),
                "   aura/fix-login-rus431".to_owned(),
                format!("{folder}{}~/code/aura-harness", pad(folder)),
                "   Local".to_owned(),
            ]
        );
        // Every text starts in one column, under the gap.
        for line in &texts {
            let lead: usize = line
                .split(|c: char| c.is_ascii_alphanumeric() || c == '~')
                .next()
                .map_or(0, UnicodeWidthStr::width);
            assert_eq!(lead, WORKSPACE_TEXT_COLUMN, "{line:?}");
        }
    }

    #[test]
    fn icons_texts_and_notes_take_the_design_colors() {
        let theme = Theme::default();
        let lines = workspace_block_lines(&block(), 60, false, &theme);
        assert_eq!(lines[0].spans[0].style.fg, Some(icon_color(&theme)));
        assert_eq!(lines[0].spans[2].style.fg, Some(theme.colors.list_primary));
        assert_eq!(lines[1].spans[1].style.fg, Some(theme.colors.muted));
        assert_eq!(lines[3].spans[1].style.fg, Some(theme.colors.muted));
    }

    #[test]
    fn hosted_rows_write_the_icons_codepoints_in_the_same_columns() {
        let theme = Theme::default();
        let lines = workspace_block_lines(&block(), 60, true, &theme);
        let first = text(&lines[0]);
        assert!(first.starts_with(Icon::Branch.codepoint()), "{first:?}");
        assert!(text(&lines[2]).starts_with(Icon::Folder.codepoint()));
        let plain = workspace_block_lines(&block(), 60, false, &theme);
        for (hosted, plain) in lines.iter().zip(&plain) {
            assert_eq!(hosted.width(), plain.width());
        }
    }

    #[test]
    fn text_too_wide_is_cut_with_an_ellipsis() {
        let theme = Theme::default();
        let lines = workspace_block_lines(&block(), 12, false, &theme);
        for line in &lines {
            assert!(line.width() <= 12, "{:?}", text(line));
        }
        assert!(text(&lines[0]).ends_with('…'), "{:?}", text(&lines[0]));
        assert_eq!(text(&lines[3]), "   Local");
    }
}
