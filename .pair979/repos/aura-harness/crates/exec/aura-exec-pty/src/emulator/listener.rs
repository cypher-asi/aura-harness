//! What the emulator tells its owner while it parses: answers to write
//! back to the program (device attributes, cursor position, colors,
//! size), the title, and text the program copied (OSC 52).

use crate::palette::{xterm_color, Palette, Rgb};
use crate::snapshot::Size;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::vte::ansi::{NamedColor, Rgb as VteRgb};
use parking_lot::Mutex;
use std::sync::Arc;

/// Most bytes of answers kept before the program reads them; a program
/// asking faster than that is answered no more.
const MAX_REPLIES: usize = 64 * 1024;

/// State the emulator's listener and its owner share.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    replies: Vec<u8>,
    title: Option<String>,
    clipboard: Option<String>,
    palette: Palette,
    size: Option<Size>,
}

impl Shared {
    pub(crate) fn take_replies(&self) -> Vec<u8> {
        std::mem::take(&mut self.state.lock().replies)
    }

    pub(crate) fn title(&self) -> Option<String> {
        self.state.lock().title.clone()
    }

    pub(crate) fn take_clipboard(&self) -> Option<String> {
        self.state.lock().clipboard.take()
    }

    pub(crate) fn set_palette(&self, palette: Palette) {
        self.state.lock().palette = palette;
    }

    pub(crate) fn set_size(&self, size: Size) {
        self.state.lock().size = Some(size);
    }

    fn reply(&self, text: &str) {
        let mut state = self.state.lock();
        if state.replies.len() + text.len() <= MAX_REPLIES {
            state.replies.extend_from_slice(text.as_bytes());
        }
    }

    /// The color the program asked for by its palette index: 0-255, or
    /// the default text and background.
    fn color(&self, index: usize) -> Option<Rgb> {
        let palette = self.state.lock().palette;
        match index {
            i if i == NamedColor::Foreground as usize => Some(palette.foreground),
            i if i == NamedColor::Background as usize => Some(palette.background),
            i if i == NamedColor::Cursor as usize => Some(palette.foreground),
            i => u8::try_from(i).ok().map(xterm_color),
        }
    }

    fn window_size(&self) -> WindowSize {
        let size = self.state.lock().size.unwrap_or(Size::new(80, 24));
        WindowSize {
            num_lines: size.rows,
            num_cols: size.cols,
            cell_width: 1,
            cell_height: 1,
        }
    }
}

/// The emulator's listener: it keeps what the emulator reports in
/// [`Shared`].
pub(crate) struct Listener {
    pub(crate) shared: Arc<Shared>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => self.shared.reply(&text),
            Event::ColorRequest(index, format) => {
                if let Some(color) = self.shared.color(index) {
                    let rgb = VteRgb {
                        r: color.r,
                        g: color.g,
                        b: color.b,
                    };
                    self.shared.reply(&format(rgb));
                }
            }
            Event::TextAreaSizeRequest(format) => {
                let answer = format(self.shared.window_size());
                self.shared.reply(&answer);
            }
            Event::Title(title) => self.shared.state.lock().title = Some(title),
            Event::ResetTitle => self.shared.state.lock().title = None,
            Event::ClipboardStore(_, text) => self.shared.state.lock().clipboard = Some(text),
            // Paste from the clipboard (OSC 52 read) is refused: a program
            // must not read what the user copied elsewhere. The rest needs
            // no answer.
            _ => {}
        }
    }
}
