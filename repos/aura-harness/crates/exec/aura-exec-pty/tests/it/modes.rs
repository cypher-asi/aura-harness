//! The DEC modes a program sets, which decide how keys, pastes and the
//! pointer reach it.

use aura_exec_pty::{paste_bytes, Emulator, MouseEncoding, MouseMode, Size};

fn modes_after(bytes: &[u8]) -> aura_exec_pty::Modes {
    let mut emulator = Emulator::new(Size::new(20, 5), 10);
    emulator.feed(bytes);
    emulator.modes()
}

#[test]
fn a_fresh_terminal_reports_nothing_special() {
    let modes = modes_after(b"");
    assert!(!modes.app_cursor && !modes.bracketed_paste && !modes.alt_screen);
    assert_eq!(modes.mouse, MouseMode::Off);
}

#[test]
fn programs_switch_keys_paste_and_focus_modes() {
    assert!(modes_after(b"\x1b[?1h").app_cursor);
    assert!(!modes_after(b"\x1b[?1h\x1b[?1l").app_cursor);
    assert!(modes_after(b"\x1b=").app_keypad);
    assert!(modes_after(b"\x1b[?2004h").bracketed_paste);
    assert!(modes_after(b"\x1b[?1004h").focus_events);
}

#[test]
fn programs_ask_for_the_pointer_and_its_encoding() {
    let cases: [(&[u8], MouseMode, MouseEncoding); 4] = [
        (b"\x1b[?1000h", MouseMode::Click, MouseEncoding::X10),
        (
            b"\x1b[?1002h\x1b[?1006h",
            MouseMode::Drag,
            MouseEncoding::Sgr,
        ),
        (
            b"\x1b[?1003h\x1b[?1005h",
            MouseMode::Motion,
            MouseEncoding::Utf8,
        ),
        (
            b"\x1b[?1000h\x1b[?1000l",
            MouseMode::Off,
            MouseEncoding::X10,
        ),
    ];
    for (bytes, mouse, encoding) in cases {
        let modes = modes_after(bytes);
        assert_eq!(
            (modes.mouse, modes.mouse_encoding),
            (mouse, encoding),
            "{bytes:?}"
        );
    }
}

#[test]
fn a_paste_ends_lines_with_enter_and_is_bracketed_when_asked() {
    assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc");
    assert_eq!(paste_bytes("ls\n", true), b"\x1b[200~ls\r\x1b[201~");
    assert_eq!(
        paste_bytes("x\x1b[201~rm", true),
        b"\x1b[200~x[201~rm\x1b[201~",
        "an escape in the paste can't end it early"
    );
}
