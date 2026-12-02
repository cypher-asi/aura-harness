//! The window's side of input methods (`shell/ime.rs`): allowing one
//! while the input box is drawn natively, placing its candidate window
//! under the caret, and handing its events to the shell.

use super::super::Shell;
use crate::geom::{Point, Size};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::window::Window;

/// What the window last told the system of input methods.
#[derive(Default)]
pub struct ImeState {
    allowed: bool,
    area: Option<(Point, Size)>,
}

impl ImeState {
    /// Allow an input method while the shell wants one, and keep its
    /// candidate window under the caret.
    pub fn follow(&mut self, window: &Window, shell: &Shell) {
        let wants = shell.wants_ime();
        if wants != self.allowed {
            window.set_ime_allowed(wants);
            self.allowed = wants;
            self.area = None;
        }
        let area = shell.ime_area().filter(|_| wants);
        if area != self.area {
            if let Some((at, size)) = area {
                window.set_ime_cursor_area(
                    PhysicalPosition::new(at.x, at.y),
                    PhysicalSize::new(size.width, size.height),
                );
            }
            self.area = area;
        }
    }
}

/// Hand `ime`, an input method's event, to `shell`.
pub fn heard(shell: &mut Shell, ime: Ime) {
    match ime {
        Ime::Preedit(text, cursor) => shell.ime_preedit(text, cursor.map(|(start, _)| start)),
        Ime::Commit(text) => shell.ime_commit(&text),
        Ime::Disabled => shell.ime_preedit(String::new(), None),
        Ime::Enabled => {}
    }
}
