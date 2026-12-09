//! What the TERMINAL tab sends a shell for keys and the pointer: xterm's
//! encodings, which full-screen programs (vim, less, htop) read.

use aura_exec_pty::{Modes, MouseEncoding, MouseMode};
use aura_ui_terminal::{encode_key, encode_mouse, MouseReport, MouseReportKind};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton};

const NONE: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

fn key(code: KeyCode, mods: KeyModifiers) -> Option<Vec<u8>> {
    encode_key(KeyEvent::new(code, mods), Modes::default())
}

#[test]
fn typed_and_control_keys_send_what_xterm_sends() {
    let cases: [(KeyCode, KeyModifiers, &[u8]); 16] = [
        (KeyCode::Char('a'), NONE, b"a"),
        (KeyCode::Char('A'), SHIFT, b"A"),
        (KeyCode::Char('é'), NONE, "é".as_bytes()),
        (KeyCode::Char('c'), CTRL, b"\x03"),
        (KeyCode::Char('d'), CTRL, b"\x04"),
        (KeyCode::Char('z'), CTRL, b"\x1a"),
        (KeyCode::Char('l'), CTRL, b"\x0c"),
        (KeyCode::Char(' '), CTRL, b"\x00"),
        (KeyCode::Char('['), CTRL, b"\x1b"),
        (KeyCode::Char('b'), ALT, b"\x1bb"),
        (KeyCode::Enter, NONE, b"\r"),
        (KeyCode::Tab, NONE, b"\t"),
        (KeyCode::BackTab, SHIFT, b"\x1b[Z"),
        (KeyCode::Backspace, NONE, b"\x7f"),
        (KeyCode::Backspace, ALT, b"\x1b\x7f"),
        (KeyCode::Esc, NONE, b"\x1b"),
    ];
    for (code, mods, sent) in cases {
        assert_eq!(key(code, mods).as_deref(), Some(sent), "{code:?} {mods:?}");
    }
}

#[test]
fn cursor_editing_and_function_keys_carry_their_modifiers() {
    let cases: [(KeyCode, KeyModifiers, &[u8]); 14] = [
        (KeyCode::Up, NONE, b"\x1b[A"),
        (KeyCode::Left, CTRL, b"\x1b[1;5D"),
        (KeyCode::Right, SHIFT | ALT, b"\x1b[1;4C"),
        (KeyCode::Home, NONE, b"\x1b[H"),
        (KeyCode::End, SHIFT, b"\x1b[1;2F"),
        (KeyCode::Insert, NONE, b"\x1b[2~"),
        (KeyCode::Delete, NONE, b"\x1b[3~"),
        (KeyCode::PageUp, NONE, b"\x1b[5~"),
        (KeyCode::PageDown, CTRL, b"\x1b[6;5~"),
        (KeyCode::F(1), NONE, b"\x1bOP"),
        (KeyCode::F(4), SHIFT, b"\x1b[1;2S"),
        (KeyCode::F(5), NONE, b"\x1b[15~"),
        (KeyCode::F(10), NONE, b"\x1b[21~"),
        (KeyCode::F(12), CTRL, b"\x1b[24;5~"),
    ];
    for (code, mods, sent) in cases {
        assert_eq!(key(code, mods).as_deref(), Some(sent), "{code:?} {mods:?}");
    }
}

#[test]
fn application_cursor_mode_sends_ss3_arrows() {
    let modes = Modes {
        app_cursor: true,
        ..Modes::default()
    };
    let up = encode_key(KeyEvent::new(KeyCode::Up, NONE), modes);
    assert_eq!(up.as_deref(), Some(&b"\x1bOA"[..]));
    let home = encode_key(KeyEvent::new(KeyCode::Home, NONE), modes);
    assert_eq!(home.as_deref(), Some(&b"\x1bOH"[..]));
    let ctrl_up = encode_key(KeyEvent::new(KeyCode::Up, CTRL), modes);
    assert_eq!(
        ctrl_up.as_deref(),
        Some(&b"\x1b[1;5A"[..]),
        "modifiers keep CSI"
    );
}

#[test]
fn releases_and_the_apps_super_keys_send_nothing() {
    let mut release = KeyEvent::new(KeyCode::Char('a'), NONE);
    release.kind = KeyEventKind::Release;
    assert_eq!(encode_key(release, Modes::default()), None);
    assert_eq!(key(KeyCode::Char('v'), KeyModifiers::SUPER), None);
}

fn report(kind: MouseReportKind, col: u16, row: u16) -> MouseReport {
    MouseReport {
        kind,
        col,
        row,
        mods: NONE,
    }
}

fn mouse_modes(mouse: MouseMode, encoding: MouseEncoding) -> Modes {
    Modes {
        mouse,
        mouse_encoding: encoding,
        ..Modes::default()
    }
}

#[test]
fn the_pointer_is_reported_only_as_the_program_asked() {
    let press = report(MouseReportKind::Press(MouseButton::Left), 4, 2);
    let drag = report(MouseReportKind::Drag(MouseButton::Left), 5, 2);
    let moved = report(MouseReportKind::Move, 6, 2);
    let off = Modes::default();
    assert_eq!(encode_mouse(press, off), None, "no mouse mode");
    let click = mouse_modes(MouseMode::Click, MouseEncoding::Sgr);
    assert!(encode_mouse(press, click).is_some());
    assert_eq!(encode_mouse(drag, click), None, "drags need ?1002");
    let drags = mouse_modes(MouseMode::Drag, MouseEncoding::Sgr);
    assert!(encode_mouse(drag, drags).is_some());
    assert_eq!(encode_mouse(moved, drags), None, "moves need ?1003");
    let motion = mouse_modes(MouseMode::Motion, MouseEncoding::Sgr);
    assert!(encode_mouse(moved, motion).is_some());
}

#[test]
fn sgr_and_x10_encode_buttons_positions_and_the_wheel() {
    let sgr = mouse_modes(MouseMode::Click, MouseEncoding::Sgr);
    let x10 = mouse_modes(MouseMode::Click, MouseEncoding::X10);
    let cases: [(MouseReport, Modes, &[u8]); 5] = [
        (
            report(MouseReportKind::Press(MouseButton::Left), 9, 4),
            sgr,
            b"\x1b[<0;10;5M",
        ),
        (
            report(MouseReportKind::Release(MouseButton::Right), 0, 0),
            sgr,
            b"\x1b[<2;1;1m",
        ),
        (
            report(MouseReportKind::WheelUp, 2, 3),
            sgr,
            b"\x1b[<64;3;4M",
        ),
        (
            report(MouseReportKind::Press(MouseButton::Left), 0, 0),
            x10,
            b"\x1b[M\x20\x21\x21",
        ),
        (
            report(MouseReportKind::Release(MouseButton::Left), 1, 1),
            x10,
            b"\x1b[M\x23\x22\x22",
        ),
    ];
    for (event, modes, sent) in cases {
        assert_eq!(
            encode_mouse(event, modes).as_deref(),
            Some(sent),
            "{event:?}"
        );
    }
    let far = report(MouseReportKind::Press(MouseButton::Left), 300, 0);
    assert_eq!(encode_mouse(far, x10), None, "X10 can't carry column 301");
}
