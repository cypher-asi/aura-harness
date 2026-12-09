//! Paste in the window: what reads the clipboard for every paste route
//! (`shell/paste.rs`), and the routes themselves.
//!
//! Ctrl+Shift+V, Cmd+V (Super) and Shift+Insert are the window's own
//! shortcuts; Ctrl+V and the text menu's Paste ask the terminal UI, which
//! asks for the clipboard before its next frame; a middle click asks it
//! for the primary selection. Each one reads through [`Shell::paste`], so
//! one reader serves them all: the window's own, in process, with the
//! clipboard tools as its fallback. Images come from the tools first,
//! as the terminal UI reads them; where no tool is installed (no
//! `wl-clipboard` or `xclip`), `arboard` reads the image and it is
//! encoded as a PNG ([`png_of`]).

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
        match clipboard::read_image() {
            Ok(Some(image)) => return Ok(Clipboard::Image(image)),
            // A tool answered: the clipboard holds no image.
            Ok(None) => {}
            // No tool to ask: arboard reads the image, or the text.
            Err(_) => {
                if let Some(png) = arboard_image() {
                    return Ok(Clipboard::Image(png));
                }
            }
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

/// The clipboard's image as a PNG, read by `arboard`; `None` when it
/// holds none or can't be read.
fn arboard_image() -> Option<Vec<u8>> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    png_of(image.width, image.height, image.bytes.into_owned())
}

/// `rgba`, `width` by `height` pixels of 8-bit RGBA, encoded as a PNG.
/// `None` when the sizes don't match the bytes.
fn png_of(width: usize, height: usize, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let width = u32::try_from(width).ok()?;
    let height = u32::try_from(height).ok()?;
    let image = image::RgbaImage::from_raw(width, height, rgba)?;
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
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

#[cfg(test)]
mod tests {
    use super::png_of;

    #[test]
    fn a_clipboard_image_is_encoded_as_a_png_the_input_attaches() {
        let png = png_of(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128]).expect("encoded");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&png).expect("decodes").to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 128]);
    }

    #[test]
    fn pixels_that_do_not_fill_the_size_are_no_image() {
        assert_eq!(png_of(2, 2, vec![0; 4]), None);
    }
}
