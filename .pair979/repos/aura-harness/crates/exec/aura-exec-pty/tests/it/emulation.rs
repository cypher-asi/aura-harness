//! The screen as xterm keeps it: text, cursor addressing, erase and
//! clear, scroll regions, the alternate screen, colors and resizing.

use aura_exec_pty::{CellWidth, Color, Emulator, Size, Snapshot};

fn screen(cols: u16, rows: u16, bytes: &[u8]) -> (Emulator, Snapshot) {
    let mut emulator = Emulator::new(Size::new(cols, rows), 100);
    emulator.feed(bytes);
    let snapshot = emulator.snapshot();
    (emulator, snapshot)
}

#[test]
fn text_and_line_breaks_fill_rows_from_the_top() {
    let (_, shot) = screen(20, 5, b"hello\r\nworld");
    assert_eq!(shot.row_text(0), "hello");
    assert_eq!(shot.row_text(1), "world");
    let cursor = shot.cursor.expect("the cursor shows");
    assert_eq!((cursor.row, cursor.col), (1, 5));
}

#[test]
fn cursor_addressing_moves_where_the_next_text_goes() {
    let cases: [(&[u8], u16, u16); 5] = [
        (b"\x1b[3;5HX", 2, 4),
        (b"\x1b[2;2H\x1b[2BX", 3, 1),
        (b"\x1b[5;10H\x1b[3DX", 4, 6),
        (b"\x1b[4;1H\x1b[AX", 2, 0),
        (b"\x1b[10GX", 0, 9),
    ];
    for (bytes, row, col) in cases {
        let (_, shot) = screen(20, 6, bytes);
        let cell = shot.cell(row, col).expect("on screen");
        assert_eq!(
            cell.ch,
            'X',
            "{:?}:\n{}",
            String::from_utf8_lossy(bytes),
            shot.text()
        );
    }
}

#[test]
fn clear_empties_the_screen_and_homes_the_cursor() {
    // What `clear` writes for xterm-256color.
    let (_, shot) = screen(20, 5, b"one\r\ntwo\r\nthree\x1b[H\x1b[2J\x1b[3J");
    assert_eq!(shot.text(), "");
    let cursor = shot.cursor.expect("the cursor shows");
    assert_eq!((cursor.row, cursor.col), (0, 0));
    assert_eq!(shot.history, 0, "\\e[3J drops the history too");
}

#[test]
fn erase_in_line_and_display_clear_their_part() {
    let cases: [(&[u8], &str); 4] = [
        (b"abcdef\x1b[1;3H\x1b[K", "ab"),
        (b"abcdef\x1b[1;3H\x1b[1K", "   def"),
        (b"abcdef\x1b[1;3H\x1b[2K", ""),
        (b"abc\r\ndef\x1b[1;2H\x1b[J", "a"),
    ];
    for (bytes, shown) in cases {
        let (_, shot) = screen(10, 3, bytes);
        assert_eq!(shot.text(), shown, "{:?}", String::from_utf8_lossy(bytes));
    }
}

#[test]
fn a_scroll_region_scrolls_only_its_rows() {
    // Rows 2-4 are the region; a line feed on its last row scrolls it.
    let (_, shot) = screen(10, 5, b"r1\r\nr2\r\nr3\r\nr4\r\nr5\x1b[2;4r\x1b[4;1H\nnew");
    assert_eq!(shot.row_text(0), "r1");
    assert_eq!(shot.row_text(1), "r3");
    assert_eq!(shot.row_text(2), "r4");
    assert_eq!(shot.row_text(3), "new");
    assert_eq!(shot.row_text(4), "r5");
}

#[test]
fn the_alternate_screen_hides_the_main_one_and_gives_it_back() {
    let mut emulator = Emulator::new(Size::new(20, 5), 100);
    emulator.feed(b"$ vim notes\r\n");
    emulator.feed(b"\x1b[?1049h\x1b[H\x1b[2J~ editing");
    let alt = emulator.snapshot();
    assert!(alt.modes.alt_screen);
    assert_eq!(alt.text(), "~ editing");

    emulator.feed(b"\x1b[?1049l");
    let main = emulator.snapshot();
    assert!(!main.modes.alt_screen);
    assert_eq!(main.row_text(0), "$ vim notes");
    assert_eq!(main.text(), "$ vim notes");
}

#[test]
fn sgr_sets_16_256_and_true_colors_and_attributes() {
    let (_, shot) = screen(
        20,
        2,
        b"\x1b[31ma\x1b[91mb\x1b[38;5;208mc\x1b[38;2;10;20;30md\x1b[48;5;17me\x1b[0mf\x1b[1;3;4;9mg\x1b[7mh",
    );
    let fg = |col| shot.cell(0, col).expect("on screen").fg;
    assert_eq!(fg(0), Color::Indexed(1));
    assert_eq!(fg(1), Color::Indexed(9));
    assert_eq!(fg(2), Color::Indexed(208));
    assert_eq!(fg(3), Color::Rgb(10, 20, 30));
    assert_eq!(shot.cell(0, 4).expect("on screen").bg, Color::Indexed(17));
    let reset = shot.cell(0, 5).expect("on screen");
    assert_eq!((reset.fg, reset.bg), (Color::Foreground, Color::Background));
    let styled = shot.cell(0, 6).expect("on screen").style;
    assert!(styled.bold && styled.italic && styled.underline && styled.strike);
    let inverse = shot.cell(0, 7).expect("on screen");
    assert_eq!(
        (inverse.fg, inverse.bg),
        (Color::Background, Color::Foreground)
    );
}

#[test]
fn a_redefined_palette_color_shows_as_the_color_set() {
    let (_, shot) = screen(10, 2, b"\x1b]4;1;rgb:12/34/56\x07\x1b[31mx");
    assert_eq!(
        shot.cell(0, 0).expect("on screen").fg,
        Color::Rgb(0x12, 0x34, 0x56)
    );
}

#[test]
fn wide_characters_take_two_cells() {
    let (_, shot) = screen(10, 2, "中a".as_bytes());
    assert_eq!(shot.cell(0, 0).expect("on screen").width, CellWidth::Wide);
    assert_eq!(shot.cell(0, 1).expect("on screen").width, CellWidth::Spacer);
    assert_eq!(shot.cell(0, 2).expect("on screen").ch, 'a');
    assert_eq!(shot.row_text(0), "中a");
}

#[test]
fn combining_characters_stay_with_their_cell() {
    let (_, shot) = screen(10, 2, "e\u{301}x".as_bytes());
    assert!(shot.cell(0, 0).expect("on screen").combined);
    assert_eq!(shot.row_text(0), "e\u{301}x");
}

#[test]
fn resizing_keeps_the_text_and_the_cursor_on_screen() {
    let mut emulator = Emulator::new(Size::new(20, 10), 100);
    emulator.feed(b"top\r\n\x1b[10;15Hbottom");
    emulator.resize(Size::new(30, 4));
    let shot = emulator.snapshot();
    assert_eq!(shot.size, Some(Size::new(30, 4)));
    assert_eq!(shot.cells.len(), 120);
    assert_eq!(shot.row_text(3), "              bottom");
    let cursor = shot.cursor.expect("the cursor shows");
    assert_eq!(cursor.row, 3);
}

#[test]
fn scrolled_back_output_shows_the_history_and_hides_the_cursor() {
    let mut emulator = Emulator::new(Size::new(10, 3), 100);
    for line in 0..10 {
        emulator.feed(format!("line {line}\r\n").as_bytes());
    }
    assert_eq!(emulator.snapshot().row_text(0), "line 8");
    emulator.scroll(3);
    let back = emulator.snapshot();
    assert_eq!(back.display_offset, 3);
    assert_eq!(back.row_text(0), "line 5");
    assert_eq!(back.cursor, None, "the cursor is below the view");
    emulator.scroll_to_bottom();
    assert_eq!(emulator.snapshot().display_offset, 0);
}

#[test]
fn the_program_is_answered_what_it_asks() {
    let mut emulator = Emulator::new(Size::new(20, 5), 100);
    emulator.feed(b"ab\x1b[6n");
    assert_eq!(emulator.take_replies(), b"\x1b[1;3R");
    emulator.feed(b"\x1b[c");
    assert!(emulator.take_replies().starts_with(b"\x1b[?"));
    emulator.feed(b"\x1b]11;?\x07");
    let answer = String::from_utf8(emulator.take_replies()).expect("text");
    assert!(answer.starts_with("\x1b]11;rgb:"), "{answer:?}");
    assert!(emulator.take_replies().is_empty(), "taken once");
}

#[test]
fn the_title_is_kept() {
    let mut emulator = Emulator::new(Size::new(20, 5), 100);
    emulator.feed(b"\x1b]2;htop\x07");
    assert_eq!(emulator.title().as_deref(), Some("htop"));
}

#[test]
fn a_synchronized_update_shows_once_it_ends_or_its_time_is_up() {
    let mut emulator = Emulator::new(Size::new(20, 5), 100);
    emulator.feed(b"\x1b[?2026hframe");
    assert_eq!(emulator.snapshot().text(), "", "held while it updates");
    let due = emulator.sync_deadline().expect("a deadline");
    assert!(emulator.end_overdue_sync(due));
    assert_eq!(emulator.snapshot().text(), "frame");

    emulator.feed(b"\x1b[?2026h more\x1b[?2026l");
    assert_eq!(emulator.snapshot().text(), "frame more");
}
