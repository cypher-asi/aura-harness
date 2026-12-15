//! The TERMINAL tab's shell: the user's own shell on a pseudo-terminal,
//! its output emulated as xterm does, for the UI to draw.
//!
//! Layer: exec
//!
//! - [`Emulator`] is the screen: alacritty_terminal's grid and parser
//!   (the main and alternate screens, scroll regions, cursor addressing,
//!   erase, SGR colors in 16, 256 and 24 bits, the DEC modes programs
//!   set) and the folder the shell reports with OSC 7. It does no I/O.
//! - [`Session`] runs a shell on a PTY and feeds its output to an
//!   emulator on threads of its own (see [`session`]).
//! - [`Snapshot`] is what the UI draws: the visible cells, the cursor and
//!   the modes, in types of this crate's own.
//!
//! alacritty_terminal is the emulator of Alacritty and Zed. It is used
//! for the screen alone: the PTY is portable-pty's, as for the agents'
//! commands, so the raw output passes here first (for OSC 7) and Windows
//! gets ConPTY.

mod emulator;
mod error;
mod osc7;
mod palette;
pub mod session;
mod snapshot;

pub use emulator::{Emulator, DEFAULT_SCROLLBACK};
pub use error::PtyError;
pub use osc7::Osc7Scanner;
pub use palette::{xterm_color, Palette, Rgb};
pub use session::{paste_bytes, Session, SessionConfig, SessionEvents, Waker, MAX_BATCH};
pub use snapshot::{
    Cell, CellStyle, CellWidth, Color, Cursor, CursorShape, Modes, MouseEncoding, MouseMode, Size,
    Snapshot,
};

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it. This crate has no other workspace
// dependency that would resolve it, so without this import cargo's
// `unused_dependencies` lint warns about it.
use workspace_hack as _;
