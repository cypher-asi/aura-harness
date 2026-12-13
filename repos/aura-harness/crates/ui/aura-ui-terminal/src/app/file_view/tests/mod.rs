//! The file view's reading of text, binary, large and media files.

use super::*;
use std::fs;

#[test]
fn text_file_is_titled_relative_to_root() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    let path = dir.path().join("src/main.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let view = FileView::load(&path, Some(dir.path()));
    assert_eq!(
        view.title,
        format!("src{}main.rs", std::path::MAIN_SEPARATOR)
    );
    assert_eq!(view.body, FileBody::Text("fn main() {}\n".to_string()));
    assert_eq!(view.extension(), "rs");
    assert_eq!(view.syntax().name, "Rust");
}

#[test]
fn syntax_prefers_the_language_then_the_path() {
    assert_eq!(
        FileView::snapshot("x.txt", "{}", "json", 1).syntax().name,
        "JSON"
    );
    let read = FileView::snapshot("docker/Dockerfile", "FROM x", "", 1);
    assert_eq!(read.syntax().name, "Dockerfile");
    let script = FileView::snapshot("run", "#!/usr/bin/env python3", "", 1);
    assert_eq!(script.syntax().name, "Python");
}

#[test]
fn binary_file_shows_note() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob.bin");
    fs::write(&path, [0x7f, b'E', b'L', b'F', 0, 1, 2]).unwrap();

    let view = FileView::load(&path, Some(dir.path()));
    assert_eq!(
        view.body,
        FileBody::Note("Binary file (7 bytes)".to_string())
    );
}

#[test]
fn oversized_binary_file_says_binary_not_too_large() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.bin");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_PREVIEW_BYTES + 1).unwrap();

    let view = FileView::load(&path, Some(dir.path()));
    let size = MAX_PREVIEW_BYTES + 1;
    assert_eq!(
        view.body,
        FileBody::Note(format!("Binary file ({size} bytes)"))
    );
    assert_eq!(view.cut_from, None);
}

#[test]
fn oversized_text_file_shows_its_first_whole_lines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.log");
    // 100-byte lines, so the limit falls inside one
    let line = format!("{}x\n", "é".repeat(49));
    let count = usize::try_from(MAX_PREVIEW_BYTES).unwrap() / line.len() + 10;
    fs::write(&path, line.repeat(count)).unwrap();

    let view = FileView::load(&path, Some(dir.path()));
    let FileBody::Text(text) = &view.body else {
        panic!("expected text, got {:?}", view.body);
    };
    assert!(text.len() as u64 <= MAX_PREVIEW_BYTES);
    assert!(text.ends_with('\n'), "cut after a whole line");
    assert_eq!(text.len() % line.len(), 0);
    assert_eq!(view.cut_from, Some((line.len() * count) as u64));
}

#[test]
fn a_large_plan_is_not_parsed_from_its_first_part() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.plan.md");
    let size = usize::try_from(MAX_PREVIEW_BYTES).unwrap() + 10;
    fs::write(&path, "a\n".repeat(size / 2)).unwrap();
    assert!(crate::app::plan_doc::PlanDoc::load(&path, Some(dir.path())).is_err());
}

#[test]
fn missing_file_shows_note() {
    let dir = tempfile::tempdir().unwrap();
    let view = FileView::load(&dir.path().join("gone.txt"), Some(dir.path()));
    assert!(matches!(view.body, FileBody::Note(note) if note.starts_with("Cannot read")));
}

mod media;
