//! What a terminal shows, copied out of the emulator for drawing: the
//! visible cells with their colors resolved, the cursor and the modes the
//! program asked for. It names no emulator type, so the UI draws it
//! without knowing how it was made.

/// Columns and rows of a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    /// Cells across, at least 1
    pub cols: u16,
    /// Rows down, at least 1
    pub rows: u16,
}

impl Size {
    /// A terminal `cols` wide and `rows` high, each at least 1.
    #[must_use]
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols: cols.max(1),
            rows: rows.max(1),
        }
    }
}

/// A cell's color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    /// The terminal's default text color
    Foreground,
    /// The terminal's default background
    Background,
    /// One of the 256 palette colors (0-15 are the ANSI ones)
    Indexed(u8),
    /// A 24-bit color
    Rgb(u8, u8, u8),
}

/// How a cell's text is drawn. Inverse video is already applied to the
/// colors and hidden text to the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(clippy::struct_excessive_bools)] // independent SGR attributes
pub struct CellStyle {
    /// SGR 1
    pub bold: bool,
    /// SGR 2
    pub dim: bool,
    /// SGR 3
    pub italic: bool,
    /// SGR 4 and its variants (double, curly, dotted, dashed)
    pub underline: bool,
    /// SGR 9
    pub strike: bool,
}

/// One cell of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    /// Its character; a space when empty
    pub ch: char,
    /// Its text color
    pub fg: Color,
    /// Its background
    pub bg: Color,
    /// Its attributes
    pub style: CellStyle,
    /// What it holds of a character two columns wide
    pub width: CellWidth,
    /// Whether combining characters follow `ch` ([`Snapshot::combining`])
    pub combined: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Foreground,
            bg: Color::Background,
            style: CellStyle::default(),
            width: CellWidth::Single,
            combined: false,
        }
    }
}

/// How much of the row a cell's character takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellWidth {
    /// One column
    Single,
    /// The first of two columns (CJK, most emoji)
    Wide,
    /// The second column of the wide character before it: draw nothing
    Spacer,
}

/// How the cursor is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorShape {
    /// A filled cell
    Block,
    /// A line under the cell
    Underline,
    /// A bar before the cell
    Beam,
    /// An outlined cell
    HollowBlock,
}

/// Where the cursor is on the visible screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cursor {
    /// Row from the top of the visible screen
    pub row: u16,
    /// Column from the left
    pub col: u16,
    /// How the program asked for it to be drawn
    pub shape: CursorShape,
}

/// Which pointer events the program asked to be told of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MouseMode {
    /// None: the pointer is the terminal's (selection, scrollback)
    #[default]
    Off,
    /// Presses and releases (`?1000`)
    Click,
    /// Those and moves with a button held (`?1002`)
    Drag,
    /// Every move (`?1003`)
    Motion,
}

/// How pointer events are written to the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MouseEncoding {
    /// `CSI M` with one byte per value (`?9`/default)
    #[default]
    X10,
    /// `CSI M` with UTF-8 values (`?1005`)
    Utf8,
    /// `CSI < b ; x ; y M/m` (`?1006`)
    Sgr,
}

/// The modes the program in the terminal set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(clippy::struct_excessive_bools)] // independent DEC private modes
pub struct Modes {
    /// Cursor keys send `ESC O` instead of `CSI` (DECCKM)
    pub app_cursor: bool,
    /// The keypad sends application codes (DECKPAM)
    pub app_keypad: bool,
    /// A paste is wrapped in `CSI 200~`/`CSI 201~` (`?2004`)
    pub bracketed_paste: bool,
    /// The alternate screen is up (`?1049`): a full-screen program
    pub alt_screen: bool,
    /// The wheel sends cursor keys on the alternate screen (`?1007`)
    pub alternate_scroll: bool,
    /// Focus in and out are reported (`?1004`)
    pub focus_events: bool,
    /// Pointer events the program wants
    pub mouse: MouseMode,
    /// How they are encoded
    pub mouse_encoding: MouseEncoding,
}

/// The visible screen of a terminal, cell by cell, row by row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Its size
    pub size: Option<Size>,
    /// `size.rows * size.cols` cells, row after row
    pub cells: Vec<Cell>,
    /// Combining characters by cell index, in index order
    pub combining: Vec<(usize, Vec<char>)>,
    /// The cursor, when it shows: hidden by the program or scrolled
    /// out of view, it is `None`
    pub cursor: Option<Cursor>,
    /// The modes at the time
    pub modes: Modes,
    /// Rows scrolled back into the history; 0 at the bottom
    pub display_offset: usize,
    /// Rows the history holds
    pub history: usize,
}

impl Snapshot {
    /// The cell at `row`, `col`, when it is on screen.
    #[must_use]
    pub fn cell(&self, row: u16, col: u16) -> Option<&Cell> {
        let size = self.size?;
        if row >= size.rows || col >= size.cols {
            return None;
        }
        self.cells
            .get(usize::from(row) * usize::from(size.cols) + usize::from(col))
    }

    /// The combining characters after the cell at `index`.
    #[must_use]
    pub fn combining_at(&self, index: usize) -> &[char] {
        self.combining
            .binary_search_by_key(&index, |(at, _)| *at)
            .map_or(&[], |found| self.combining[found].1.as_slice())
    }

    /// Row `row` as text, trailing blanks trimmed: for tests and copying.
    #[must_use]
    pub fn row_text(&self, row: u16) -> String {
        let Some(size) = self.size else {
            return String::new();
        };
        let mut text = String::new();
        for col in 0..size.cols {
            let Some(cell) = self.cell(row, col) else {
                break;
            };
            if cell.width == CellWidth::Spacer {
                continue;
            }
            text.push(cell.ch);
            if cell.combined {
                let index = usize::from(row) * usize::from(size.cols) + usize::from(col);
                text.extend(self.combining_at(index));
            }
        }
        text.trim_end().to_string()
    }

    /// Every row as text, joined by newlines, trailing blank rows
    /// trimmed.
    #[must_use]
    pub fn text(&self) -> String {
        let rows = self.size.map_or(0, |size| size.rows);
        let lines: Vec<String> = (0..rows).map(|row| self.row_text(row)).collect();
        lines.join("\n").trim_end().to_string()
    }
}
