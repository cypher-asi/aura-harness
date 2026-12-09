//! The pointer over the shell: reported to the program in the encoding
//! it asked for, or, when it asked for none, the wheel scrolls back
//! through the history (on the alternate screen it sends cursor keys, as
//! xterm's alternate scroll does) and clicks select as anywhere else.
//! Shift held keeps the pointer the app's even when the program wants it.

use crate::app::App;
use aura_exec_pty::{Modes, MouseEncoding, MouseMode};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// Rows the wheel scrolls per notch.
const WHEEL_ROWS: i32 = 3;

/// What happened to the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseReportKind {
    /// A button went down
    Press(MouseButton),
    /// A button came up
    Release(MouseButton),
    /// The pointer moved with a button down
    Drag(MouseButton),
    /// The pointer moved with no button down
    Move,
    /// The wheel turned up
    WheelUp,
    /// The wheel turned down
    WheelDown,
}

/// A pointer event on the shell's screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseReport {
    /// What happened
    pub kind: MouseReportKind,
    /// Column on the shell's screen, from 0
    pub col: u16,
    /// Row on the shell's screen, from 0
    pub row: u16,
    /// Keys held
    pub mods: KeyModifiers,
}

/// The bytes that tell the program of `report`, given its `modes`;
/// `None` when it didn't ask for such events, or X10 can't carry the
/// position.
#[must_use]
pub fn encode_mouse(report: MouseReport, modes: Modes) -> Option<Vec<u8>> {
    let wanted = match report.kind {
        MouseReportKind::Press(_)
        | MouseReportKind::Release(_)
        | MouseReportKind::WheelUp
        | MouseReportKind::WheelDown => modes.mouse != MouseMode::Off,
        MouseReportKind::Drag(_) => matches!(modes.mouse, MouseMode::Drag | MouseMode::Motion),
        MouseReportKind::Move => modes.mouse == MouseMode::Motion,
    };
    if !wanted {
        return None;
    }
    let sgr = modes.mouse_encoding == MouseEncoding::Sgr;
    let code = button_code(report, sgr) + modifier_code(report.mods);
    let (x, y) = (u32::from(report.col) + 1, u32::from(report.row) + 1);
    match modes.mouse_encoding {
        MouseEncoding::Sgr => {
            let end = if matches!(report.kind, MouseReportKind::Release(_)) {
                'm'
            } else {
                'M'
            };
            Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes())
        }
        MouseEncoding::X10 => {
            let byte = |value: u32| u8::try_from(value + 32).ok();
            Some(vec![0x1b, b'[', b'M', byte(code)?, byte(x)?, byte(y)?])
        }
        MouseEncoding::Utf8 => {
            let mut text = String::from("\x1b[M");
            for value in [code, x, y] {
                text.push(char::from_u32(value + 32)?);
            }
            Some(text.into_bytes())
        }
    }
}

/// The button part of the code: 0-2 for the buttons, 3 for a release
/// outside SGR, +32 for motion, 64/65 for the wheel.
fn button_code(report: MouseReport, sgr: bool) -> u32 {
    let button = |button: MouseButton| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    match report.kind {
        MouseReportKind::Press(b) => button(b),
        MouseReportKind::Release(b) if sgr => button(b),
        MouseReportKind::Release(_) => 3,
        MouseReportKind::Drag(b) => 32 + button(b),
        MouseReportKind::Move => 35,
        MouseReportKind::WheelUp => 64,
        MouseReportKind::WheelDown => 65,
    }
}

fn modifier_code(mods: KeyModifiers) -> u32 {
    let mut code = 0;
    if mods.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if mods.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if mods.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    code
}

/// `kind` as a report, when it is one the terminal knows.
fn report_kind(kind: MouseEventKind) -> Option<MouseReportKind> {
    Some(match kind {
        MouseEventKind::Down(b) => MouseReportKind::Press(b),
        MouseEventKind::Up(b) => MouseReportKind::Release(b),
        MouseEventKind::Drag(b) => MouseReportKind::Drag(b),
        MouseEventKind::Moved => MouseReportKind::Move,
        MouseEventKind::ScrollUp => MouseReportKind::WheelUp,
        MouseEventKind::ScrollDown => MouseReportKind::WheelDown,
        _ => return None,
    })
}

impl App {
    /// Take `mouse` for the shell on screen when it is over it: report
    /// it to the program, or scroll. Returns whether it was taken.
    pub(in crate::app) fn pty_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(area) = self.pty.area else {
            return false;
        };
        let over = mouse.column >= area.x
            && mouse.column < area.right()
            && mouse.row >= area.y
            && mouse.row < area.bottom();
        if !over || !self.terminal_takes_keys() {
            return false;
        }
        let (Some(session), Some(kind)) = (self.live_terminal().cloned(), report_kind(mouse.kind))
        else {
            return false;
        };
        let modes = session.modes();
        let report = MouseReport {
            kind,
            col: mouse.column - area.x,
            row: mouse.row - area.y,
            mods: mouse.modifiers,
        };
        if !mouse.modifiers.contains(KeyModifiers::SHIFT) {
            if let Some(bytes) = encode_mouse(report, modes) {
                let _ = session.write(&bytes);
                return true;
            }
        }
        let up = match kind {
            MouseReportKind::WheelUp => true,
            MouseReportKind::WheelDown => false,
            _ => return false,
        };
        if modes.alt_screen && modes.alternate_scroll {
            let arrow = if up { 'A' } else { 'B' };
            let lead = if modes.app_cursor { "\x1bO" } else { "\x1b[" };
            let _ = session.write(format!("{lead}{arrow}").repeat(3).as_bytes());
        } else {
            session.scroll(if up { WHEEL_ROWS } else { -WHEEL_ROWS });
        }
        self.ticks.redraw = true;
        true
    }
}
