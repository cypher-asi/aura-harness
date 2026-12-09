//! OSC 7: the folder the shell reports, however the output is split.

use aura_exec_pty::{Emulator, Osc7Scanner, Size};
use std::path::PathBuf;

#[test]
fn the_folder_is_read_from_bel_and_st_ended_sequences() {
    let cases: [(&[u8], Option<&str>); 6] = [
        (b"\x1b]7;file://host/home/me\x07", Some("/home/me")),
        (b"\x1b]7;file://host/tmp/a%20b\x1b\\", Some("/tmp/a b")),
        (b"\x1b]7;file:///srv\x07", Some("/srv")),
        (b"\x1b]7;/bare/path\x07", Some("/bare/path")),
        (b"\x1b]2;title\x07", None),
        (b"\x1b]7;not-a-path\x07", None),
    ];
    for (bytes, folder) in cases {
        let mut scanner = Osc7Scanner::default();
        assert_eq!(
            scanner.scan(bytes),
            folder.map(PathBuf::from),
            "{}",
            String::from_utf8_lossy(bytes)
        );
    }
}

#[test]
fn a_sequence_split_across_reads_is_still_found() {
    let whole = b"prompt \x1b]7;file://h/var/log\x1b\\$ ";
    for split in 1..whole.len() {
        let mut scanner = Osc7Scanner::default();
        let first = scanner.scan(&whole[..split]);
        let second = scanner.scan(&whole[split..]);
        assert_eq!(
            first.or(second),
            Some(PathBuf::from("/var/log")),
            "split at {split}"
        );
    }
}

#[test]
fn the_last_folder_of_a_read_wins() {
    let mut scanner = Osc7Scanner::default();
    let found = scanner.scan(b"\x1b]7;file://h/a\x07\x1b]7;file://h/b\x07");
    assert_eq!(found, Some(PathBuf::from("/b")));
}

#[test]
fn the_emulator_reports_a_new_folder_once_and_draws_nothing_for_it() {
    let mut emulator = Emulator::new(Size::new(20, 3), 10);
    assert!(emulator.feed(b"\x1b]7;file://h/work\x07$ "));
    assert!(
        !emulator.feed(b"\x1b]7;file://h/work\x07"),
        "the same folder"
    );
    assert_eq!(emulator.cwd(), Some(PathBuf::from("/work").as_path()));
    assert_eq!(emulator.snapshot().text(), "$");
}
