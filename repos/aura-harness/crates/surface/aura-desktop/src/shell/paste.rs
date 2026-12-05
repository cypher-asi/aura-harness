//! Paste in the window: what reads the clipboard for every paste route
//! (`shell/paste.rs`), and the routes themselves.
//!
//! Ctrl+Shift+V, Cmd+V (Super) and Shift+Insert are the window's own
//! shortcuts; Ctrl+V and the text menu's Paste ask the terminal UI, which
//! asks for the clipboard before its next frame; a middle click asks it
//! for the primary selection. Each one reads through [`Shell::paste`], so
//! one reader serves them all: the window's own, in process, with the
//! clipboard tools as its fallback. Images still come from the tools
//! first, as `arboard` is built without its image support.

use super::Shell;
use aura_ui_terminal::clipboard::{self, Clipboard, Selection};
use std::io;

/// How the window reads a selection: [`system_read`], or a test's fake.
pub type Reader = fn(Selection) -> io::Result<Clipboard>;

/// Read `selection` from the system. The clipboard's image comes from
/// the clipboard tools, as the terminal UI reads it; text comes from
/// `arboard`, the library the window copies with, so a paste needs no
/// `xclip` or `wl-clipboard`. Where arboard can't reach the selection
/// the tools read it instead.
///
/// # Errors
/// Returns the tools' error when arboard failed and they did too.
pub fn system_read(selection: Selection) -> io::Result<Clipboard> {
    if selection == Selection::Clipboard {
        // No tool to ask is no image: arboard still reads the text.
        if let Ok(Some(image)) = clipboard::read_image() {
            return Ok(Clipboard::Image(image));
        }
    }
    match arboard_text(selection) {
        Ok(Some(text)) if !text.is_empty() => Ok(Clipboard::Text(text)),
        Ok(_) => Ok(Clipboard::Empty),
        Err(error) => {
            tracing::debug!(%error, ?selection, "arboard could not read; asking the clipboard tools");
            clipboard::read_selection(selection)
        }
    }
}

/// The text `selection` holds; `None` when it holds no text.
fn arboard_text(selection: Selection) -> Result<Option<String>, arboard::Error> {
    let mut board = arboard::Clipboard::new()?;
    match get_text(&mut board, selection) {
        Ok(text) => Ok(Some(text)),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "android", target_os = "emscripten"))
))]
fn get_text(
    board: &mut arboard::Clipboard,
    selection: Selection,
) -> Result<String, arboard::Error> {
    use arboard::{GetExtLinux, LinuxClipboardKind};
    let kind = match selection {
        Selection::Clipboard => LinuxClipboardKind::Clipboard,
        Selection::Primary => LinuxClipboardKind::Primary,
    };
    board.get().clipboard(kind).text()
}

/// macOS and Windows have no primary selection: it holds nothing.
#[cfg(not(all(
    unix,
    not(any(target_os = "macos", target_os = "android", target_os = "emscripten"))
)))]
fn get_text(
    board: &mut arboard::Clipboard,
    selection: Selection,
) -> Result<String, arboard::Error> {
    match selection {
        Selection::Clipboard => board.get_text(),
        Selection::Primary => Err(arboard::Error::ContentNotAvailable),
    }
}

impl Shell {
    /// Read `selection` now and paste it into the tab in front: the
    /// clipboard as its Paste does, the primary selection as a middle
    /// click does.
    pub(super) fn paste(&mut self, selection: Selection) {
        let read = (self.paste_reader)(selection);
        let tui = &mut self.tabs.front_mut().tui;
        match selection {
            Selection::Clipboard => tui.paste_clipboard(read),
            Selection::Primary => tui.paste_primary(read),
        }
    }

    /// Paste what the tab in front asked for since its last frame: the
    /// clipboard (Ctrl+V, the text menu's Paste) and the primary
    /// selection (a middle click).
    pub(super) fn take_pastes(&mut self) {
        let tui = &mut self.tabs.front_mut().tui;
        let clipboard = tui.take_paste_request();
        let primary = tui.take_primary_paste_request();
        if clipboard {
            self.paste(Selection::Clipboard);
        }
        if primary {
            self.paste(Selection::Primary);
        }
    }
}
