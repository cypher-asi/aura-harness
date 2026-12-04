//! The notice under the lowest right panel, in a box of its own.
//!
//! The box is the panel's width and bordered as the panels are, on the
//! panel's background with no fill of its own. It takes the rows the
//! panel's bottom border rises from, and fades in and out whole, border
//! and words together.

use crate::components::content_text;
use crate::themes::Theme;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    symbols::border,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// What is kept blank inside each side border, a column per space.
const PAD: &str = " ";

/// Columns, or rows, the box's border takes on its two sides.
const BORDER: usize = 2;

/// Narrowest the words are wrapped. A panel too narrow for a box with
/// this much room leaves the notice to the footer.
const MIN_TEXT: usize = 8;

/// How a notice lays out in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeLayout {
    /// Rows the box takes, its borders included. Zero when it does not
    /// [`fits`].
    pub rows: u16,
    /// Wrapped lines below the ones the box shows
    pub overflow: usize,
    /// Columns the words wrap to
    pub text_width: usize,
}

/// What one frame draws in the box.
#[derive(Debug, Clone, Copy)]
pub struct NoticeBox<'a> {
    /// The status glyph, drawn in the terminal face
    pub icon: &'a str,
    pub icon_color: Color,
    /// The message, drawn in the content face
    pub text: &'a str,
    /// The box's border, the panels' own color
    pub border: Color,
    /// Whether the border's lines are drawn: off with the panel's own
    /// borders, the box keeps its size and its words their cells
    pub outlined: bool,
    /// First wrapped line drawn
    pub scroll: usize,
}

/// Whether a box `width` columns wide and up to `max_rows` tall has room
/// for a line of words after a glyph `lead` columns wide.
#[must_use]
pub fn fits(lead: usize, width: u16, max_rows: u16) -> bool {
    usize::from(max_rows) > BORDER && text_width(lead, width) >= MIN_TEXT
}

/// How `text` lays out in a box `width` columns wide and up to
/// `max_rows` tall, after a glyph `lead` columns wide.
#[must_use]
pub fn layout(text: &str, lead: usize, width: u16, max_rows: u16) -> NoticeLayout {
    let text_width = text_width(lead, width);
    if !fits(lead, width, max_rows) {
        return NoticeLayout {
            rows: 0,
            overflow: 0,
            text_width,
        };
    }
    let lines = wrap(text, text_width).len();
    let shown = lines.min(usize::from(max_rows) - BORDER);
    NoticeLayout {
        rows: u16::try_from(shown + BORDER).unwrap_or(max_rows),
        overflow: lines - shown,
        text_width,
    }
}

/// Columns the words wrap to in a box `width` columns wide.
fn text_width(lead: usize, width: u16) -> usize {
    usize::from(width).saturating_sub(BORDER + PAD.len() * 2 + lead)
}

/// Draw `notice` in `area`, the panel's width. A box cut short shows its
/// top border first. Nothing sets a fill: every cell keeps the panel's
/// background.
pub fn render_notice_box(frame: &mut Frame, area: Rect, notice: NoticeBox<'_>, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    let lines = if notice.outlined {
        border::PLAIN
    } else {
        border::EMPTY
    };
    let block = Block::bordered()
        .border_set(lines)
        .border_style(Style::default().fg(notice.border));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lead = format!("{} ", notice.icon);
    let lead_width = display_width(&lead);
    let text_width = usize::from(inner.width).saturating_sub(PAD.len() * 2 + lead_width);
    if inner.height == 0 || text_width == 0 {
        return;
    }
    let indent = " ".repeat(lead_width);
    let icon = Style::default().fg(notice.icon_color);
    let words = content_text(theme);
    let lines: Vec<Line<'static>> = wrap(notice.text, text_width)
        .into_iter()
        .skip(notice.scroll)
        .take(usize::from(inner.height))
        .enumerate()
        .map(|(i, line)| {
            let head = if i == 0 {
                Span::styled(lead.clone(), icon)
            } else {
                Span::raw(indent.clone())
            };
            Line::from(vec![Span::raw(PAD), head, Span::styled(line, words)])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Wrap `text` at word boundaries into lines of at most `max_width`.
fn wrap(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut width = 0;
    for word in text.split_whitespace() {
        let word_width = display_width(word);
        if width == 0 {
            (current, width) = start_line(word, word_width, max_width, &mut lines);
        } else if width + 1 + word_width <= max_width {
            current.push(' ');
            current.push_str(word);
            width += 1 + word_width;
        } else {
            lines.push(std::mem::take(&mut current));
            (current, width) = start_line(word, word_width, max_width, &mut lines);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn start_line(
    word: &str,
    word_width: usize,
    max_width: usize,
    lines: &mut Vec<String>,
) -> (String, usize) {
    if word_width <= max_width {
        return (word.to_string(), word_width);
    }
    let mut chunk = String::new();
    let mut chunk_width = 0;
    for c in word.chars() {
        let char_width = c.width().unwrap_or(1);
        if chunk_width + char_width > max_width && !chunk.is_empty() {
            lines.push(std::mem::take(&mut chunk));
            chunk_width = 0;
        }
        chunk.push(c);
        chunk_width += char_width;
    }
    let width = display_width(&chunk);
    (chunk, width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::CONTENT_MARK;
    use ratatui::{backend::TestBackend, Terminal};

    fn draw(area: Rect, notice: NoticeBox<'_>) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal
            .draw(|frame| render_notice_box(frame, area, notice, &Theme::cyber()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn notice(text: &str) -> NoticeBox<'_> {
        let theme = Theme::cyber();
        NoticeBox {
            icon: "✓",
            icon_color: theme.colors.success,
            text,
            border: theme.colors.faint,
            outlined: true,
            scroll: 0,
        }
    }

    #[test]
    fn a_short_notice_takes_a_line_between_its_borders() {
        let layout = layout("Copied 4 characters", 2, 40, 20);
        assert_eq!(layout.rows, 3);
        assert_eq!(layout.overflow, 0);
        assert_eq!(layout.text_width, 40 - 2 - 2 - 2);
    }

    #[test]
    fn a_long_notice_wraps_up_to_the_rows_it_may_take() {
        let text = (0..40)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let layout = layout(&text, 2, 20, 7);
        assert_eq!(layout.rows, 7, "the most it may take");
        assert!(layout.overflow > 0);
        assert_eq!(layout.text_width, 20 - 2 - 2 - 2);
    }

    #[test]
    fn a_box_needs_a_line_of_words_and_room_to_wrap_them() {
        assert!(fits(2, 20, 3));
        assert!(!fits(2, 20, 2), "no row between the borders");
        assert!(!fits(2, 13, 10), "too narrow to wrap");
        assert_eq!(layout("anything", 2, 13, 10).rows, 0);
    }

    #[test]
    fn the_box_is_bordered_on_the_panels_background_and_its_words_are_content() {
        let theme = Theme::cyber();
        let area = Rect::new(0, 0, 24, 3);
        let buffer = draw(area, notice("Copied 4 characters"));
        let rows = rows(&buffer);
        assert_eq!(rows[0], format!("┌{}┐", "─".repeat(22)));
        assert_eq!(rows[2], format!("└{}┘", "─".repeat(22)));
        assert!(rows[1].starts_with("│ ✓ Copied"), "{:?}", rows[1]);
        assert!(rows[1].ends_with('│'), "{:?}", rows[1]);
        assert_eq!(buffer[(0, 0)].fg, theme.colors.faint, "the panels' border");
        for y in 0..area.height {
            for x in 0..area.width {
                assert_eq!(buffer[(x, y)].bg, Color::Reset, "no fill at ({x}, {y})");
            }
        }
        assert_ne!(
            buffer[(2, 1)].underline_color,
            CONTENT_MARK,
            "the glyph stays terminal"
        );
        assert_eq!(
            buffer[(4, 1)].underline_color,
            CONTENT_MARK,
            "the words are content text"
        );
    }

    #[test]
    fn a_box_cut_short_shows_its_top_border_first() {
        let cut = rows(&draw(Rect::new(0, 0, 24, 1), notice("Copied 4 characters")));
        assert_eq!(cut[0], format!("┌{}┐", "─".repeat(22)));
    }

    #[test]
    fn a_box_without_lines_keeps_its_words_where_they_were() {
        let area = Rect::new(0, 0, 24, 3);
        let lined = rows(&draw(area, notice("Copied 4 characters")));
        let bare = NoticeBox {
            outlined: false,
            ..notice("Copied 4 characters")
        };
        let blank = rows(&draw(area, bare));
        assert_eq!(blank[0].trim(), "", "no top line");
        assert_eq!(blank[2].trim(), "", "no bottom line");
        assert_eq!(blank[1].chars().next(), Some(' '), "no side");
        assert_eq!(blank[1].chars().last(), Some(' '));
        let inner = |row: &str| row.chars().skip(1).take(22).collect::<String>();
        assert_eq!(inner(&blank[1]), inner(&lined[1]), "the words stay put");
    }
}
