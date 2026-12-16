//! Single cells and laid-out paragraphs through zui.
//!
//! A canvas plots its cells one by one, reading back what it plotted
//! (a route's corners join what a cell holds): [`plot`] and [`write`]
//! draw one line of runs into the cells they name, at once, as a
//! terminal's `set_symbol` and `set_stringn` did. A wrapped or scrolled
//! paragraph is laid out by the terminal's own rules ([`paragraph`]) and its
//! rows drawn through the line bridge, so its words break where they
//! always did.

use super::lines;
use ratatui::buffer::{Buffer, Cell, CellDiffOption};
use ratatui::layout::Rect as Area;
use ratatui::style::{Color as TermColor, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use unicode_width::UnicodeWidthStr;

/// Write `text` from cell `(x, y)` in `style`, in at most `room` cells,
/// as one run of the line bridge.
pub fn write(buf: &mut Buffer, (x, y): (u16, u16), text: &str, room: u16, style: Style) {
    let area = Area::new(x, y, room, 1);
    let line = Line::from(Span::styled(text.to_string(), style));
    lines::draw(buf, area, std::slice::from_ref(&line));
}

/// Plot `symbol` in the cell at `(x, y)` in `style`: one cell, or the
/// two of a wide symbol.
pub fn plot(buf: &mut Buffer, at: (u16, u16), symbol: &str, style: Style) {
    let room = u16::try_from(symbol.width().max(1)).unwrap_or(1);
    // Setting a cell's symbol leaves the cells a wide one covers be.
    let next = (at.0.saturating_add(1), at.1);
    let covered = (room > 1).then(|| buf.cell(next).cloned()).flatten();
    write(buf, at, symbol, room, style);
    if let Some(cell) = covered {
        buf[next] = cell;
    }
}

/// [`plot`] over a cell left to a front end ([`host`]), which it then
/// shows: what is plotted is drawn over the hosted canvas.
pub fn plot_shown(buf: &mut Buffer, at: (u16, u16), symbol: &str, style: Style) {
    plot(buf, at, symbol, style);
    if let Some(cell) = buf.cell_mut(at) {
        cell.set_diff_option(CellDiffOption::None);
    }
}

/// Blank the cells of `area` and leave them to a front end that draws
/// what goes there itself (a hosted canvas): they are skipped when the
/// frame is shown, until something is drawn over them.
pub fn host(buf: &mut Buffer, area: Area) {
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.reset();
                cell.set_diff_option(CellDiffOption::Skip);
            }
        }
    }
}

/// Set the one cell at `at` to hold `symbol` in `style`, however many
/// characters it has: a run of text packed into fewer cells than its
/// characters, for a front end that draws it in a face of its own and
/// reads each cell's characters back.
pub fn pack(buf: &mut Buffer, at: (u16, u16), symbol: &str, style: Style) {
    if let Some(cell) = buf.cell_mut(at) {
        cell.reset();
        cell.set_symbol(symbol).set_style(style);
    }
}

/// Lay the cells of `from` in `area` into `buf` with their top left at
/// `to`, as they are: a view drawn into a grid of its own and shown in
/// part of the screen. Cells off either buffer are left out.
pub fn paste(buf: &mut Buffer, from: &Buffer, area: Area, to: (u16, u16)) {
    for row in 0..area.height {
        for column in 0..area.width {
            let source = (area.x.saturating_add(column), area.y.saturating_add(row));
            let Some(cell) = from.cell(source) else {
                continue;
            };
            let at = (to.0.saturating_add(column), to.1.saturating_add(row));
            if let Some(slot) = buf.cell_mut(at) {
                *slot = cell.clone();
            }
        }
    }
}

/// A colour no line sets, standing for a look a paragraph left alone.
const UNTOUCHED: TermColor = TermColor::Rgb(1, 2, 3);
/// The symbol of a cell a paragraph left alone.
const MARK: &str = "\u{1}";

/// Draw `shown` into `area` of `buf` as a terminal's paragraph shows it:
/// wrapped to the area's width keeping its blanks, when `wrap`, and
/// scrolled down `scroll` rows. The paragraph's layout is the
/// terminal's, so words break where they always did; each row it wrote
/// is drawn through the line bridge, in the looks it gave its cells and
/// leaving unset what it left unset.
pub fn paragraph<'a>(
    buf: &mut Buffer,
    area: Area,
    shown: impl Into<Text<'a>>,
    (scroll, wrap): (u16, bool),
) {
    let area = area.intersection(buf.area);
    let laid = lay_out(shown, (area.width, area.height), (scroll, wrap));
    for y in 0..area.height {
        if let Some((x, line)) = row(&laid, y) {
            let at = Area::new(area.x + x, area.y + y, area.width - x, 1);
            let hidden = hidden_cells(buf, &laid, (area, y));
            lines::draw(buf, at, std::slice::from_ref(&line));
            for (at, cell) in hidden {
                buf[at] = cell;
            }
        }
    }
}

/// The cells of row `y` a wide symbol the paragraph laid out covers
/// after its first, as `buf` holds them in `area`: a paragraph leaves
/// them be, where a line of runs clears them.
fn hidden_cells(buf: &Buffer, laid: &Buffer, (area, y): (Area, u16)) -> Vec<((u16, u16), Cell)> {
    let mut out = Vec::new();
    let mut x = 0;
    while x < laid.area.width {
        let width = laid[(x, y)].symbol().width().max(1);
        for k in 1..width {
            let at = (area.x + x + u16::try_from(k).unwrap_or(0), area.y + y);
            if let Some(cell) = buf.cell(at) {
                out.push((at, cell.clone()));
            }
        }
        x = x.saturating_add(u16::try_from(width).unwrap_or(1));
    }
    out
}

/// [`paragraph`] on `ground`: its look laid over every cell of `area`
/// first, as a styled paragraph's is, symbols kept, then `shown` over it.
pub fn paragraph_on<'a>(buf: &mut Buffer, area: Area, shown: impl Into<Text<'a>>, look: Style) {
    ground(buf, area, look);
    paragraph(buf, area, shown, (0, false));
}

/// Lay `look` over the cells of `area`, their symbols kept, as a styled
/// paragraph's ground is: what it sets replaces the cells' own, what it
/// leaves unset stays. A menu's lit row runs over its frame's sides so.
pub fn ground(buf: &mut Buffer, area: Area, look: Style) {
    buf.set_style(area.intersection(buf.area), look);
}

/// `shown` laid out by a terminal's paragraph in a grid `width` by
/// `height`, every cell it leaves alone holding the untouched mark.
fn lay_out<'a>(
    shown: impl Into<Text<'a>>,
    (width, height): (u16, u16),
    (scroll, wrap): (u16, bool),
) -> Buffer {
    let area = Area::new(0, 0, width, height);
    let mut laid = Buffer::empty(area);
    let blank = Style::default()
        .fg(UNTOUCHED)
        .bg(UNTOUCHED)
        .underline_color(UNTOUCHED);
    for cell in &mut laid.content {
        cell.set_symbol(MARK).set_style(blank);
    }
    let mut paragraph = Paragraph::new(shown).scroll((scroll, 0));
    if wrap {
        paragraph = paragraph.wrap(Wrap { trim: false });
    }
    paragraph.render(area, &mut laid);
    laid
}

/// The cells of row `y` of `laid` the paragraph wrote, from the first to
/// the last, as spans each in one look; with the column of the first.
fn row(laid: &Buffer, y: u16) -> Option<(u16, Line<'static>)> {
    let cells: Vec<&Cell> = (0..laid.area.width).map(|x| &laid[(x, y)]).collect();
    let start = cells.iter().position(|cell| cell.symbol() != MARK)?;
    let end = cells.iter().rposition(|cell| cell.symbol() != MARK)? + 1;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut text = String::new();
    let mut look: Option<Style> = None;
    let mut covered = 0;
    for cell in cells.get(start..end).unwrap_or_default() {
        if covered > 0 {
            // The cells a wide symbol takes after its first.
            covered -= 1;
            continue;
        }
        let style = look_of(cell);
        if let Some(held) = look.filter(|held| *held != style) {
            spans.push(Span::styled(std::mem::take(&mut text), held));
        }
        look = Some(style);
        let symbol = if cell.symbol() == MARK {
            " "
        } else {
            cell.symbol()
        };
        text.push_str(symbol);
        covered = symbol.width().saturating_sub(1);
    }
    if let Some(look) = look {
        spans.push(Span::styled(text, look));
    }
    let start = u16::try_from(start).unwrap_or(u16::MAX);
    Some((start, Line::from(spans)))
}

/// The look a paragraph gave `cell`: only what it set.
fn look_of(cell: &Cell) -> Style {
    let mut style = Style::default().add_modifier(cell.modifier);
    if cell.fg != UNTOUCHED {
        style = style.fg(cell.fg);
    }
    if cell.bg != UNTOUCHED {
        style = style.bg(cell.bg);
    }
    if cell.underline_color != UNTOUCHED {
        style = style.underline_color(cell.underline_color);
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Modifier;

    fn sample() -> Vec<Line<'static>> {
        vec![
            Line::from(vec![
                Span::raw("the parser drops "),
                Span::styled("the last token", Style::default().fg(TermColor::Gray)),
                Span::styled(
                    " when a line ends",
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::default(),
            Line::styled(
                "  indented and long enough to wrap twice over",
                TermColor::Red,
            ),
            Line::from("centred").alignment(ratatui::layout::Alignment::Center),
            Line::from("短い 日本語の 文章も 折り返す"),
        ]
    }

    /// `buf` with a look of its own under everything, so a paragraph
    /// that leaves a cell's colour alone shows.
    fn ground() -> Buffer {
        let mut buf = Buffer::empty(Area::new(0, 0, 14, 9));
        buf.set_style(buf.area, Style::default().fg(TermColor::Blue));
        buf
    }

    #[test]
    fn a_reflowed_paragraph_draws_as_the_paragraph_does() {
        let area = Area::new(1, 1, 12, 7);
        for (wrap, scroll) in [(true, 0), (true, 2), (false, 1)] {
            let mut want = ground();
            let mut laid = Paragraph::new(sample()).scroll((scroll, 0));
            if wrap {
                laid = laid.wrap(Wrap { trim: false });
            }
            laid.render(area, &mut want);
            let mut got = ground();
            paragraph(&mut got, area, sample(), (scroll, wrap));
            assert_eq!(got, want, "wrap {wrap} scroll {scroll}");
        }
    }

    #[test]
    fn a_paragraph_on_a_ground_draws_as_the_styled_paragraph_does() {
        let area = Area::new(1, 1, 12, 3);
        let look = Style::default().bg(TermColor::DarkGray);
        let mut want = ground();
        want.set_string(0, 1, "under everything", Style::default());
        let mut got = want.clone();
        Paragraph::new(sample()).style(look).render(area, &mut want);
        paragraph_on(&mut got, area, sample(), look);
        assert_eq!(got, want);
    }

    #[test]
    fn a_ground_restyles_cells_and_keeps_their_symbols() {
        let mut buf = ground();
        buf.set_string(0, 1, "│ lit │", Style::default().fg(TermColor::Gray));
        super::ground(
            &mut buf,
            Area::new(0, 1, 7, 1),
            Style::default().bg(TermColor::DarkGray),
        );
        assert_eq!(buf[(0, 1)].symbol(), "│");
        assert_eq!(buf[(0, 1)].fg, TermColor::Gray);
        assert_eq!(buf[(0, 1)].bg, TermColor::DarkGray);
        assert_eq!(buf[(7, 1)].bg, TermColor::Reset, "only the area");
    }

    #[test]
    fn a_plot_sets_a_cell_as_setting_its_symbol_and_style_does() {
        let style = Style::default()
            .fg(TermColor::Gray)
            .add_modifier(Modifier::BOLD);
        for symbol in ["─", "x", "┼", "💻"] {
            let mut want = ground();
            want[(3, 2)].set_symbol(symbol).set_style(style);
            let mut got = ground();
            plot(&mut got, (3, 2), symbol, style);
            assert_eq!(got, want, "{symbol}");
        }
        let mut want = ground();
        want.set_stringn(2, 4, "a long label", 5, style);
        let mut got = ground();
        write(&mut got, (2, 4), "a long label", 5, style);
        assert_eq!(got, want);
    }
}
