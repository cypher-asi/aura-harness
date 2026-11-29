//! An empty channel's chat: its `#slug` as a banner, over its
//! coordinator's welcome ([`ChannelWelcome`]).
//!
//! The banner takes the biggest form that fits the chat's text area,
//! after room for the welcome: the figlet Sub-Zero style ([`subzero`])
//! on one line, then the block font's [`Size::Large`], then
//! [`Size::Small`], then small lines broken after the slug's hyphens,
//! then the plain `#slug` in bold. It never draws past the area.

mod font;
mod subzero;
#[cfg(test)]
mod tests;

use super::chat_panel::{pack_prose, prose_columns};
use super::markdown::wrap_spans;
use super::text::Measure;
use crate::{
    app::{ChannelWelcome, ProseRow},
    Theme,
};
use font::Size;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    Frame,
};

/// Most lines a slug broken at its hyphens is drawn on; past that it
/// reads as the plain `#slug`.
const MAX_BANNER_LINES: usize = 3;

/// How the banner spells a slug.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Banner {
    /// Pixel art, a string per row, its lines a blank row apart
    Art(Vec<String>),
    /// The plain `#slug`, in bold, cut to fit
    Plain(String),
}

/// The banner of `slug` that fits `width` cells across and `height`
/// rows down.
fn fit_banner(slug: &str, width: usize, height: usize) -> Banner {
    if subzero::draws(slug)
        && subzero::ROWS <= height
        && subzero::width(slug).is_some_and(|wide| wide <= width)
    {
        if let Some(rows) = subzero::render(slug) {
            return Banner::Art(rows);
        }
    }
    if font::draws(slug) {
        for size in [Size::Large, Size::Small] {
            if size.width(slug) <= width && size.rows() <= height {
                if let Some(rows) = font::render(slug, size) {
                    return Banner::Art(rows);
                }
            }
        }
        if let Some(rows) = broken_at_hyphens(slug, width, height) {
            return Banner::Art(rows);
        }
    }
    Banner::Plain(plain(slug, width))
}

/// `slug` drawn small on two or more lines broken after its hyphens,
/// each line fitting `width`, all of them `height`. `None` when a part
/// is too wide or the lines too many.
fn broken_at_hyphens(slug: &str, width: usize, height: usize) -> Option<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for part in slug.split_inclusive('-') {
        match lines.last_mut() {
            Some(line) if Size::Small.width(&format!("{line}{part}")) <= width => {
                line.push_str(part);
            }
            _ if Size::Small.width(part) <= width => lines.push(part.to_string()),
            _ => return None,
        }
    }
    let tall = lines.len() * Size::Small.rows() + lines.len().saturating_sub(1);
    if lines.len() < 2 || lines.len() > MAX_BANNER_LINES || tall > height {
        return None;
    }
    let mut rows = Vec::with_capacity(tall);
    for (at, line) in lines.iter().enumerate() {
        if at > 0 {
            rows.push(String::new());
        }
        rows.extend(font::render(line, Size::Small)?);
    }
    Some(rows)
}

/// `#slug` cut to `width` characters, marked with `…` when cut.
fn plain(slug: &str, width: usize) -> String {
    let full = format!("#{slug}");
    if full.chars().count() <= width {
        return full;
    }
    let keep = width.saturating_sub(1);
    let cut: String = full.chars().take(keep).collect();
    if width == 0 {
        String::new()
    } else {
        format!("{cut}…")
    }
}

/// The welcome's lines at `width`, wrapped as `measure` sets prose: its
/// paragraphs in `text` a blank row apart, then the hint in `muted`.
fn welcome_lines(
    welcome: &ChannelWelcome,
    width: usize,
    measure: Measure,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let wrap = |words: &str, style: Style| {
        let spans = [Span::styled(words.to_string(), style)];
        wrap_spans(&spans, width, (&[], &[]), measure)
    };
    let text = Style::default().fg(theme.colors.text);
    let mut lines = Vec::new();
    for paragraph in &welcome.paragraphs {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(wrap(paragraph, text));
    }
    lines.push(Line::default());
    lines.extend(wrap(&welcome.hint, Style::default().fg(theme.colors.muted)));
    lines
}

/// The banner's rows: its pixel art in `primary`, or the plain `#slug` in
/// bold.
fn banner_lines(banner: Banner, theme: &Theme) -> Vec<Line<'static>> {
    match banner {
        Banner::Art(rows) => {
            let art = Style::default().fg(theme.colors.primary);
            rows.into_iter()
                .map(|row| Line::from(Span::styled(row, art)))
                .collect()
        }
        Banner::Plain(text) => {
            let bold = Style::default()
                .fg(theme.colors.foreground)
                .add_modifier(Modifier::BOLD);
            vec![Line::from(Span::styled(text, bold))]
        }
    }
}

/// Draw `welcome` in `area`, the chat's text area: the banner, then a
/// blank row and the welcome, clipped below. The welcome's words are
/// prose, as posts are, so a front end with a proportional face sets them
/// in it; the banner stays on the grid. Returns the prose rows.
pub(super) fn render_channel_welcome(
    frame: &mut Frame,
    area: Rect,
    (welcome, measure): (&ChannelWelcome, Measure),
    theme: &Theme,
) -> Vec<ProseRow> {
    if area.is_empty() {
        return Vec::new();
    }
    let width = usize::from(area.width);
    let words = welcome_lines(welcome, width, measure, theme);
    let room = usize::from(area.height).saturating_sub(words.len() + 1);
    let mut lines = banner_lines(fit_banner(&welcome.slug, width, room), theme);
    lines.push(Line::default());
    let words_start = lines.len();
    lines.extend(words);
    draw_lines(
        frame.buffer_mut(),
        area,
        (&lines, words_start),
        (measure, theme),
    )
}

/// Draw `lines` down from the top of `area`, as many as fit, and return
/// the prose rows: those from `words_start` on that hold text, packed into
/// the cells they cover in `measure`'s face.
fn draw_lines(
    buffer: &mut Buffer,
    area: Rect,
    (lines, words_start): (&[Line<'static>], usize),
    (measure, theme): (Measure, &Theme),
) -> Vec<ProseRow> {
    let mut prose = Vec::new();
    for (index, (y, line)) in (area.y..area.bottom()).zip(lines).enumerate() {
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        if index < words_start || line.width() == 0 {
            buffer.set_line(row.x, y, line, row.width);
            continue;
        }
        let (width, code) = if measure.is_grid() {
            buffer.set_line(row.x, y, line, row.width);
            prose_columns(line, row, theme)
        } else {
            pack_prose(buffer, line, (row, 0), measure, theme)
        };
        prose.push(ProseRow::new(buffer, (row.x, y), (width, 0), code));
    }
    prose
}
