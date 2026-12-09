//! The chat's shell drawn in the TERMINAL tab: its screen cell by cell,
//! in the colors the program chose (the default ones are the theme's),
//! and its cursor in the shape the program asked for.
//!
//! Each row goes through zui's line bridge as runs of cells drawn alike.
//! The screen is copied out of the shell only on frames that draw; the
//! host then sends only the cells that changed (ratatui's diff in a
//! terminal, the row cache on the desktop).

use crate::{App, Theme};
use aura_exec_pty::{
    CellWidth, Color as PtyColor, Cursor, CursorShape, Palette, Rgb, Size, Snapshot,
};
use aura_ui_widgets::zui_look::{cell_lines, lines};
use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    Frame,
};

/// Draw the chat's shell into `area`, asking for it when it has none yet.
/// Returns whether it was drawn: until it comes, and where there is none,
/// the line-at-a-time terminal is drawn instead.
pub(super) fn render_pty(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> bool {
    if area.is_empty() {
        return false;
    }
    let size = Size::new(area.width, area.height);
    app.set_pty_area(area);
    let Some((screen, exit)) = app.pty_screen(size, palette(theme)) else {
        return false;
    };
    let block = screen
        .cursor
        .filter(|cursor| exit.is_none() && cursor.shape != CursorShape::Beam);
    let rows = screen_lines(screen, block, theme);
    let beam = screen
        .cursor
        .filter(|cursor| exit.is_none() && cursor.shape == CursorShape::Beam);
    let buf = frame.buffer_mut();
    lines::draw(buf, area, &rows);
    if let Some(exit) = exit {
        let note = match exit {
            Some(code) => format!(" The shell exited ({code}). Enter starts a new one. "),
            None => " The shell exited. Enter starts a new one. ".to_string(),
        };
        let muted = Style::default().fg(theme.colors.muted);
        cell_lines::write(buf, (area.x, area.bottom() - 1), &note, area.width, muted);
    }
    if let Some(cursor) = beam {
        frame.set_cursor_position(Position::new(area.x + cursor.col, area.y + cursor.row));
    }
    true
}

/// The theme's text and background, for programs that ask (vim picks its
/// light or dark scheme by the background).
fn palette(theme: &Theme) -> Palette {
    let rgb = |color: Color| match color {
        Color::Rgb(r, g, b) => Some(Rgb::new(r, g, b)),
        _ => None,
    };
    let fallback = Palette::default();
    Palette {
        foreground: rgb(theme.colors.foreground).unwrap_or(fallback.foreground),
        background: rgb(theme.colors.background).unwrap_or(fallback.background),
    }
}

/// The screen as lines of runs, a run for each stretch of cells drawn
/// alike, trailing blanks left out. The `block` cursor's cell is drawn
/// in reverse.
fn screen_lines(screen: &Snapshot, block: Option<Cursor>, theme: &Theme) -> Vec<Line<'static>> {
    let Some(size) = screen.size else {
        return Vec::new();
    };
    let blank = cell_style(&aura_exec_pty::Cell::default(), theme);
    (0..size.rows)
        .map(|row| {
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut run = String::new();
            let mut look = blank;
            for col in 0..size.cols {
                let index = usize::from(row) * usize::from(size.cols) + usize::from(col);
                let Some(cell) = screen.cells.get(index) else {
                    break;
                };
                if cell.width == CellWidth::Spacer {
                    continue;
                }
                let mut style = cell_style(cell, theme);
                if block.is_some_and(|at| (at.row, at.col) == (row, col)) {
                    style = reversed(style, theme);
                }
                if style != look && !run.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut run), look));
                }
                look = style;
                run.push(cell.ch);
                if cell.combined {
                    run.extend(screen.combining_at(index));
                }
            }
            if look == blank {
                run.truncate(run.trim_end_matches(' ').len());
            }
            if !run.is_empty() {
                spans.push(Span::styled(run, look));
            }
            Line::from(spans)
        })
        .collect()
}

/// How `cell` is drawn: the program's colors, the theme's for the
/// defaults; the default background is the panel's own.
fn cell_style(cell: &aura_exec_pty::Cell, theme: &Theme) -> Style {
    let fg = match cell.fg {
        PtyColor::Foreground => theme.colors.foreground,
        PtyColor::Background => theme.colors.background,
        other => color(other),
    };
    let mut style = Style::default().fg(fg);
    match cell.bg {
        PtyColor::Background => {}
        PtyColor::Foreground => style = style.bg(theme.colors.foreground),
        other => style = style.bg(color(other)),
    }
    let mut modifier = Modifier::empty();
    let look = cell.style;
    modifier.set(Modifier::BOLD, look.bold);
    modifier.set(Modifier::DIM, look.dim);
    modifier.set(Modifier::ITALIC, look.italic);
    modifier.set(Modifier::UNDERLINED, look.underline);
    modifier.set(Modifier::CROSSED_OUT, look.strike);
    style.add_modifier(modifier)
}

/// `style` in reverse, as a block cursor shows the cell under it.
fn reversed(style: Style, theme: &Theme) -> Style {
    let fg = style.fg.unwrap_or(theme.colors.foreground);
    let bg = style.bg.unwrap_or(theme.colors.background);
    style.fg(bg).bg(fg)
}

fn color(color: PtyColor) -> Color {
    match color {
        PtyColor::Indexed(index) => Color::Indexed(index),
        PtyColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
        PtyColor::Foreground | PtyColor::Background => Color::Reset,
    }
}
