//! The chat's shell drawn in the TERMINAL tab: its screen cell by cell,
//! in the colors the program chose (the default ones are the theme's),
//! and its cursor in the shape the program asked for.
//!
//! The screen is copied out of the shell only on frames that draw; the
//! host then sends only the cells that changed (ratatui's diff in a
//! terminal, the row cache on the desktop).

use crate::{App, Theme};
use aura_exec_pty::{
    Cell, CellWidth, Color as PtyColor, Cursor, CursorShape, Palette, Rgb, Size, Snapshot,
};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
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
    let muted = Style::default().fg(theme.colors.muted);
    let buf = frame.buffer_mut();
    draw_cells(buf, area, screen, theme);
    let cursor = screen.cursor;
    if let Some(exit) = exit {
        let note = match exit {
            Some(code) => format!(" The shell exited ({code}). Enter starts a new one. "),
            None => " The shell exited. Enter starts a new one. ".to_string(),
        };
        let row = area.bottom() - 1;
        buf.set_stringn(area.x, row, note, usize::from(area.width), muted);
        return true;
    }
    if let Some(cursor) = cursor {
        draw_cursor(frame, area, cursor, theme);
    }
    true
}

/// The cursor in the shape the program asked for: a block is the cell in
/// reverse, a beam the frame's own cursor.
fn draw_cursor(frame: &mut Frame, area: Rect, cursor: Cursor, theme: &Theme) {
    let buf = frame.buffer_mut();
    let at = Position::new(area.x + cursor.col, area.y + cursor.row);
    match cursor.shape {
        CursorShape::Block | CursorShape::HollowBlock => {
            // The cell in reverse: its text in the background's color.
            let cell = &mut buf[at];
            cell.bg = match cell.fg {
                Color::Reset => theme.colors.foreground,
                fg => fg,
            };
            cell.fg = theme.colors.background;
        }
        CursorShape::Underline => buf[at].modifier.insert(Modifier::UNDERLINED),
        CursorShape::Beam => frame.set_cursor_position(at),
    }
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

fn draw_cells(buf: &mut Buffer, area: Rect, screen: &Snapshot, theme: &Theme) {
    let Some(size) = screen.size else {
        return;
    };
    let cols = size.cols.min(area.width);
    let rows = size.rows.min(area.height);
    let mut symbol = String::new();
    for row in 0..rows {
        for col in 0..cols {
            let index = usize::from(row) * usize::from(size.cols) + usize::from(col);
            let Some(cell) = screen.cells.get(index) else {
                continue;
            };
            let target = &mut buf[(area.x + col, area.y + row)];
            if cell.width == CellWidth::Spacer {
                // Covered by the wide character before it.
                target.reset();
                continue;
            }
            if cell.combined {
                symbol.clear();
                symbol.push(cell.ch);
                symbol.extend(screen.combining_at(index));
                target.set_symbol(&symbol);
            } else {
                target.set_char(cell.ch);
            }
            style_cell(target, cell, theme);
        }
    }
}

fn style_cell(target: &mut ratatui::buffer::Cell, cell: &Cell, theme: &Theme) {
    target.fg = match cell.fg {
        PtyColor::Foreground => theme.colors.foreground,
        PtyColor::Background => theme.colors.background,
        other => color(other),
    };
    match cell.bg {
        // The panel's own background shows through.
        PtyColor::Background => {}
        PtyColor::Foreground => target.bg = theme.colors.foreground,
        other => target.bg = color(other),
    }
    let mut modifier = Modifier::empty();
    let style = cell.style;
    modifier.set(Modifier::BOLD, style.bold);
    modifier.set(Modifier::DIM, style.dim);
    modifier.set(Modifier::ITALIC, style.italic);
    modifier.set(Modifier::UNDERLINED, style.underline);
    modifier.set(Modifier::CROSSED_OUT, style.strike);
    target.modifier = modifier;
}

fn color(color: PtyColor) -> Color {
    match color {
        PtyColor::Indexed(index) => Color::Indexed(index),
        PtyColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
        PtyColor::Foreground | PtyColor::Background => Color::Reset,
    }
}
