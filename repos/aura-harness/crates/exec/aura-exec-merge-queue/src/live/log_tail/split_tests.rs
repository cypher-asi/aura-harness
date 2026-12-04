//! Splitting a check's log into lines: every line comes out as the old
//! drain-from-the-front loop gave it, however the log is cut into reads.

#![allow(clippy::unwrap_used)]

use super::*;

/// The lines `take_lines` hands out of `text`, and what it leaves.
fn split(text: &str) -> (Vec<String>, String) {
    let mut text = text.to_string();
    let mut lines = Vec::new();
    take_lines(&mut text, |line| lines.push(line.to_string()));
    (lines, text)
}

/// The loop `read_more` used before the one-pass split, kept to compare.
fn split_the_old_way(text: &mut String, lines: &mut Vec<String>) {
    while let Some(end) = text.find('\n') {
        let line: String = text.drain(..=end).collect();
        lines.push(line.trim_end_matches(['\n', '\r']).to_string());
    }
}

#[test]
fn whole_lines_are_taken_without_their_ending_and_the_rest_is_kept() {
    let cases: [(&str, &[&str], &str); 11] = [
        ("", &[], ""),
        ("no newline", &[], "no newline"),
        ("\n", &[""], ""),
        ("\n\n", &["", ""], ""),
        ("one\ntwo\n", &["one", "two"], ""),
        ("one\r\ntwo\r\n", &["one", "two"], ""),
        ("a\r\r\n", &["a"], ""),
        ("mid\rline\n", &["mid\rline"], ""),
        ("done\nhalf", &["done"], "half"),
        ("done\r\nhalf\r", &["done"], "half\r"),
        ("grüße ✓\r\nété", &["grüße ✓"], "été"),
    ];
    for (text, lines, rest) in cases {
        let want: (Vec<String>, String) = (
            lines.iter().map(ToString::to_string).collect(),
            rest.to_string(),
        );
        assert_eq!(split(text), want, "{text:?}");
        let (mut old, mut old_lines) = (text.to_string(), Vec::new());
        split_the_old_way(&mut old, &mut old_lines);
        assert_eq!((old_lines, old), want, "the old way: {text:?}");
    }
}

#[test]
fn reads_cut_anywhere_give_the_same_lines_as_before() {
    let log = "queue-check: one\r\n\nzwei ünd drei\n\r\nmid\rline\r\r\nend ✓\npartial é";
    let want = [
        "queue-check: one",
        "",
        "zwei ünd drei",
        "",
        "mid\rline",
        "end ✓",
    ];
    let cuts: Vec<usize> = (0..=log.len())
        .filter(|&at| log.is_char_boundary(at))
        .collect();
    for (n, &first) in cuts.iter().enumerate() {
        for &second in &cuts[n..] {
            let reads = [&log[..first], &log[first..second], &log[second..]];
            let (mut new, mut new_lines) = (String::new(), Vec::new());
            let (mut old, mut old_lines) = (String::new(), Vec::new());
            for read in reads {
                new.push_str(read);
                take_lines(&mut new, |line| new_lines.push(line.to_string()));
                old.push_str(read);
                split_the_old_way(&mut old, &mut old_lines);
            }
            assert_eq!(
                (&new_lines, &new),
                (&old_lines, &old),
                "cut at {first}, {second}"
            );
            assert_eq!(new_lines, want, "cut at {first}, {second}");
            assert_eq!(new, "partial é");
        }
    }
}

/// `log` grown with lines the parser drops until it is `at` bytes long.
fn pad_to(log: &mut String, at: usize) {
    while log.len() < at {
        let room = at - log.len();
        let width = room.min(80);
        log.push_str(&"x".repeat(width - 1));
        log.push('\n');
    }
}

#[tokio::test]
async fn a_log_read_in_chunks_gives_each_line_once_whatever_falls_on_a_boundary() {
    let chunk = usize::try_from(CHUNK).unwrap();
    let mut log = "queue-check: note: first\r\n".to_string();
    // A line across the first chunk's end.
    pad_to(&mut log, chunk - 10);
    log.push_str("queue-check: note: across the chunk\r\n");
    // The second chunk ends between a line's `\r` and its `\n`.
    let split_crlf = "queue-check: note: crlf split\r";
    pad_to(&mut log, 2 * chunk - split_crlf.len());
    log.push_str(split_crlf);
    assert_eq!(log.len(), 2 * chunk);
    log.push_str("\nqueue-check: note: last");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("check.log");
    tokio::fs::write(&path, &log).await.unwrap();
    let feed = Feed::new();
    let entry = crate::live::tests::entry("q1", "aura/x");
    feed.begin(std::slice::from_ref(&entry));
    let (_, mut rx) = feed.subscribe();
    let mut reading = Reading::default();
    let mut reads = 1;
    while reading.read_more(&path, &feed).await {
        reads += 1;
    }

    assert_eq!(reads, 3);
    let mut said = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let crate::LiveKind::Line { text, .. } = event.kind {
            said.push(text);
        }
    }
    assert_eq!(said, ["first", "across the chunk", "crlf split"]);
    assert_eq!(reading.partial, "queue-check: note: last");
}
