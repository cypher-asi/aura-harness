//! The xterm emulator: alacritty_terminal's grid and parser, fed the raw
//! output of a program. It keeps the screens (main and alternate), the
//! scrollback, the cursor and the modes, answers the program's queries,
//! and reads the folder the shell reports (OSC 7).
//!
//! It does no I/O: [`crate::Session`] feeds it a pseudo-terminal's
//! output, and tests feed it bytes directly.

mod convert;
mod listener;

use crate::osc7::Osc7Scanner;
use crate::palette::Palette;
use crate::snapshot::{Modes, Size, Snapshot};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use listener::{Listener, Shared};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Rows of history kept above the screen by default.
pub const DEFAULT_SCROLLBACK: usize = 10_000;

/// The emulator's size, as alacritty_terminal measures it.
struct TermSize(Size);

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.0.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.0.cols)
    }
}

/// A terminal screen driven by the bytes a program writes.
pub struct Emulator {
    term: Term<Listener>,
    parser: Processor,
    osc7: Osc7Scanner,
    shared: Arc<Shared>,
    size: Size,
    cwd: Option<PathBuf>,
}

impl std::fmt::Debug for Emulator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emulator")
            .field("size", &self.size)
            .field("cwd", &self.cwd)
            .finish_non_exhaustive()
    }
}

impl Emulator {
    /// An empty screen of `size`, keeping `scrollback` rows of history.
    #[must_use]
    pub fn new(size: Size, scrollback: usize) -> Self {
        let shared = Arc::new(Shared::default());
        shared.set_size(size);
        let config = Config {
            scrolling_history: scrollback,
            ..Config::default()
        };
        let listener = Listener {
            shared: Arc::clone(&shared),
        };
        Self {
            term: Term::new(config, &TermSize(size), listener),
            parser: Processor::new(),
            osc7: Osc7Scanner::default(),
            shared,
            size,
            cwd: None,
        }
    }

    /// Parse `bytes`, the program's next output. Returns whether it
    /// reported a new folder (OSC 7).
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        let moved = self
            .osc7
            .scan(bytes)
            .filter(|dir| self.cwd.as_deref() != Some(dir.as_path()));
        self.parser.advance(&mut self.term, bytes);
        match moved {
            Some(dir) => {
                self.cwd = Some(dir);
                true
            }
            None => false,
        }
    }

    /// The answers the program asked for since the last call (device
    /// attributes, cursor position, colors), to write back to it.
    #[must_use]
    pub fn take_replies(&mut self) -> Vec<u8> {
        self.shared.take_replies()
    }

    /// When a synchronized update (`?2026`) the program began must be
    /// shown even though it never ended it.
    #[must_use]
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// End a synchronized update whose deadline passed, drawing what it
    /// held. Returns whether one was ended.
    pub fn end_overdue_sync(&mut self, now: Instant) -> bool {
        if self.sync_deadline().is_some_and(|due| due <= now) {
            self.parser.stop_sync(&mut self.term);
            return true;
        }
        false
    }

    /// Make the screen `size`, reflowing what it holds.
    pub fn resize(&mut self, size: Size) {
        if size == self.size {
            return;
        }
        self.size = size;
        self.shared.set_size(size);
        self.term.resize(TermSize(size));
    }

    /// The screen's size.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    /// Scroll the view `lines` into the history (up) when positive, back
    /// down when negative. The program sees nothing of it.
    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    /// Show the bottom of the screen again, as typing does.
    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Copy what is visible into `into`, reusing its storage.
    pub fn snapshot_into(&self, into: &mut Snapshot) {
        convert::fill(&self.term, self.size, into);
    }

    /// What is visible now.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot::default();
        self.snapshot_into(&mut snapshot);
        snapshot
    }

    /// The modes the program set.
    #[must_use]
    pub fn modes(&self) -> Modes {
        convert::modes(*self.term.mode())
    }

    /// The folder the shell last reported (OSC 7).
    #[must_use]
    pub fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// The window title the program set (OSC 0/2).
    #[must_use]
    pub fn title(&self) -> Option<String> {
        self.shared.title()
    }

    /// Text the program copied (OSC 52), once.
    #[must_use]
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.shared.take_clipboard()
    }

    /// The colors programs that ask are told the terminal has.
    pub fn set_palette(&mut self, palette: Palette) {
        self.shared.set_palette(palette);
    }
}
