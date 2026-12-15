//! alacritty_terminal's cells and modes turned into the crate's own
//! [`Snapshot`] types.

use crate::snapshot::{
    Cell, CellStyle, CellWidth, Color, Cursor, CursorShape, Modes, MouseEncoding, MouseMode, Size,
    Snapshot,
};
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell as TermCell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as TermColor, CursorShape as TermShape, NamedColor};

/// Copy `term`'s visible screen, `size`, into `into`.
pub(super) fn fill<T: EventListener>(term: &Term<T>, size: Size, into: &mut Snapshot) {
    let grid = term.grid();
    let offset = grid.display_offset();
    let cols = usize::from(size.cols).min(grid.columns());
    let rows = usize::from(size.rows).min(grid.screen_lines());
    into.size = Some(size);
    into.cells.clear();
    into.cells.resize(
        usize::from(size.rows) * usize::from(size.cols),
        Cell::default(),
    );
    into.combining.clear();
    let colors = term.colors();
    let offset_lines = i32::try_from(offset).unwrap_or(i32::MAX);
    for row in 0..rows {
        let line = Line(i32::try_from(row).unwrap_or(i32::MAX) - offset_lines);
        let cells = &grid[line];
        for col in 0..cols {
            let index = row * usize::from(size.cols) + col;
            let source = &cells[Column(col)];
            into.cells[index] = cell(source, colors);
            if let Some(extra) = source.zerowidth() {
                into.cells[index].combined = true;
                into.combining.push((index, extra.to_vec()));
            }
        }
    }
    into.cursor = cursor(term, offset, size);
    into.modes = modes(*term.mode());
    into.display_offset = offset;
    into.history = grid.history_size();
}

fn cell(source: &TermCell, colors: &Colors) -> Cell {
    let flags = source.flags;
    let mut fg = color(source.fg, colors);
    let mut bg = color(source.bg, colors);
    if flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    let hidden = flags.contains(Flags::HIDDEN);
    let width = if flags.contains(Flags::WIDE_CHAR_SPACER) {
        CellWidth::Spacer
    } else if flags.contains(Flags::WIDE_CHAR) {
        CellWidth::Wide
    } else {
        CellWidth::Single
    };
    let ch = match source.c {
        _ if hidden => ' ',
        // A tab is stored where it was written; it shows as blank.
        '\t' | '\0' => ' ',
        ch => ch,
    };
    Cell {
        ch,
        fg,
        bg,
        style: CellStyle {
            bold: flags.contains(Flags::BOLD),
            dim: flags.contains(Flags::DIM),
            italic: flags.contains(Flags::ITALIC),
            underline: flags.intersects(Flags::ALL_UNDERLINES),
            strike: flags.contains(Flags::STRIKEOUT),
        },
        width,
        combined: false,
    }
}

/// `source` as the crate names colors: a palette color the program
/// redefined (OSC 4) becomes the color it set.
fn color(source: TermColor, colors: &Colors) -> Color {
    let indexed = |index: u8| match colors[usize::from(index)] {
        Some(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        None => Color::Indexed(index),
    };
    match source {
        TermColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        TermColor::Indexed(index) => indexed(index),
        TermColor::Named(named) => match named {
            NamedColor::Background => Color::Background,
            NamedColor::Foreground
            | NamedColor::BrightForeground
            | NamedColor::DimForeground
            | NamedColor::Cursor => Color::Foreground,
            named => {
                let value = named as usize;
                let dim = NamedColor::DimBlack as usize;
                let index = if value >= dim { value - dim } else { value };
                u8::try_from(index).map_or(Color::Foreground, indexed)
            }
        },
    }
}

/// The cursor on the visible screen: `None` when hidden or scrolled away.
fn cursor<T: EventListener>(term: &Term<T>, offset: usize, size: Size) -> Option<Cursor> {
    let content = term.renderable_content();
    let shape = match content.cursor.shape {
        TermShape::Hidden => return None,
        TermShape::Block => CursorShape::Block,
        TermShape::Underline => CursorShape::Underline,
        TermShape::Beam => CursorShape::Beam,
        TermShape::HollowBlock => CursorShape::HollowBlock,
    };
    let point = content.cursor.point;
    let row = i64::from(point.line.0) + i64::try_from(offset).unwrap_or(i64::MAX);
    let row = u16::try_from(row).ok().filter(|row| *row < size.rows)?;
    let col = u16::try_from(point.column.0)
        .ok()?
        .min(size.cols.saturating_sub(1));
    Some(Cursor { row, col, shape })
}

/// `mode` as the crate names modes.
pub(super) fn modes(mode: TermMode) -> Modes {
    let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
        MouseMode::Motion
    } else if mode.contains(TermMode::MOUSE_DRAG) {
        MouseMode::Drag
    } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
        MouseMode::Click
    } else {
        MouseMode::Off
    };
    let mouse_encoding = if mode.contains(TermMode::SGR_MOUSE) {
        MouseEncoding::Sgr
    } else if mode.contains(TermMode::UTF8_MOUSE) {
        MouseEncoding::Utf8
    } else {
        MouseEncoding::X10
    };
    Modes {
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        app_keypad: mode.contains(TermMode::APP_KEYPAD),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
        focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
        mouse,
        mouse_encoding,
    }
}
