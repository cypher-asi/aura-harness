//! The notice under the lowest right panel.
//!
//! It is the panel's own width and sits on the same background as the
//! panel, with no second fill and no card inside the column. The panel's
//! bottom border moves up to open the rows; the words then fade in, and
//! fade out when the notice is done.

use crate::animation::fade_in;
use crate::components::content_text;
use crate::themes::Theme;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Columns kept blank at each side of the words. The band itself stays
/// the full width of the panel.
const PAD: usize = 1;

/// Narrowest the words are wrapped. A panel tighter than this keeps the
/// notice on its footer row.
const MIN_TEXT: usize = 8;

/// How a notice lays out in a panel `width` by `height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandLayout {
    /// Rows the panel gives up. Zero when the words fit on one line of
    /// the panel, so its bottom border stays where it is.
    pub rows: u16,
    /// Wrapped rows that sit below the ones `rows` shows.
    pub overflow: usize,
    /// Columns the words wrap to.
    pub text_width: usize,
}

/// What one frame draws into the open band.
pub struct Band<'a> {
    /// The status glyph, drawn in the terminal face.
    pub icon: &'a str,
    pub icon_color: Color,
    /// The message, drawn in the content face.
    pub text: &'a str,
    /// Fade from hidden to shown, as `part` of `whole`. `(1, 1)` is fully
    /// shown. A zero `whole` is fully shown too.
    pub fade: (usize, usize),
    /// First wrapped row to draw.
    pub scroll: usize,
}

/// How `text` lays out under a panel `width` columns by `height` rows.
/// `lead` is the columns of the icon and the space after it.
#[must_use]
pub fn layout(text: &str, lead: usize, width: u16, height: u16) -> BandLayout {
    let columns = usize::from(width);
    let flat = lead.saturating_add(display_width(text));
    let text_width = columns.saturating_sub(PAD * 2 + lead);
    if flat <= columns || text_width < MIN_TEXT || height < 3 {
        return BandLayout {
            rows: 0,
            overflow: 0,
            text_width,
        };
    }
    let lines = wrap(text, text_width).len();
    let cap = usize::from(height / 3).max(1);
    let shown = lines.min(cap);
    BandLayout {
        rows: u16::try_from(shown).unwrap_or(u16::MAX),
        overflow: lines - shown,
        text_width,
    }
}

/// Draw `band` into `area`, which is the full width of the right panel.
/// Every cell keeps the panel's own background: nothing here sets a fill.
pub fn render_band(frame: &mut Frame, area: Rect, band: Band<'_>, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    let lead = format!("{} ", band.icon);
    let lead_width = display_width(&lead);
    let text_width = usize::from(area.width).saturating_sub(PAD * 2 + lead_width);
    if text_width == 0 {
        return;
    }
    let indent = " ".repeat(lead_width);
    let icon = Style::default().fg(band.icon_color);
    let words = content_text(theme);
    let mut lines: Vec<Line<'static>> = wrap(band.text, text_width)
        .into_iter()
        .skip(band.scroll)
        .take(usize::from(area.height))
        .enumerate()
        .map(|(i, line)| {
            let head = if i == 0 {
                Span::styled(lead.clone(), icon)
            } else {
                Span::raw(indent.clone())
            };
            Line::from(vec![
                Span::raw(" ".repeat(PAD)),
                head,
                Span::styled(line, words),
            ])
        })
        .collect();
    if band.fade.1 > 0 {
        fade_in(&mut lines, band.fade, theme);
    }
    frame.render_widget(Paragraph::new(lines), area);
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

    fn draw(area: Rect, band: Band<'_>) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal
            .draw(|frame| render_band(frame, area, band, &Theme::cyber()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn a_short_line_does_not_open_the_panel() {
        let layout = layout("Copied 4 characters", 2, 40, 20);
        assert_eq!(layout.rows, 0);
    }

    #[test]
    fn a_long_message_opens_a_band_capped_at_a_third_of_the_panel() {
        let text = (0..40)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let layout = layout(&text, 2, 20, 21);
        assert_eq!(layout.rows, 7, "a third of the panel");
        assert!(layout.overflow > 0);
        assert_eq!(layout.text_width, 20 - 2 - 2);
    }

    #[test]
    fn the_band_is_the_panels_width_on_one_background_and_the_words_are_content() {
        let theme = Theme::cyber();
        let area = Rect::new(0, 0, 24, 3);
        let text = "Ship deck consistency pass and proof layout";
        let buffer = draw(
            area,
            Band {
                icon: "✓",
                icon_color: theme.colors.success,
                text,
                fade: (1, 1),
                scroll: 0,
            },
        );
        for y in 0..area.height {
            for x in 0..area.width {
                let cell = &buffer[(x, y)];
                assert_eq!(cell.bg, Color::Reset, "no second fill at ({x}, {y})");
                assert_ne!(cell.bg, theme.colors.surface);
            }
        }
        assert_eq!(buffer[(1, 0)].symbol(), "✓");
        assert_ne!(
            buffer[(1, 0)].underline_color,
            CONTENT_MARK,
            "the glyph stays terminal"
        );
        let word = (0..area.width)
            .find(|&x| buffer[(x, 0)].underline_color == CONTENT_MARK)
            .expect("the words are content text");
        assert!(buffer[(word, 0)].symbol().chars().next().is_some());
        assert_eq!(
            buffer.area.width, area.width,
            "the band is as wide as the area it was given, the panel"
        );
        let row: String = (0..area.width).map(|x| buffer[(x, 0)].symbol()).collect();
        assert!(!row.contains('┌'), "no card inside the panel: {row}");
    }
}
