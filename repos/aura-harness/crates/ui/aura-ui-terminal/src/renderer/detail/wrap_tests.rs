//! Wrapping prose and a run's output: breaks at word and path
//! boundaries, a hanging indent, and counts that match what is drawn.

use super::wrap::{
    hang_row_count, hang_wrap, hanging_indent, lead_row_count, lead_rows, row_count, row_starts,
};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

fn text(line: &Line<'_>) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn wrapped(line: &str, width: usize) -> Vec<String> {
    hang_wrap(Line::from(line.to_string()), width)
        .iter()
        .map(text)
        .collect()
}

const TEST_LINE: &str = "  test tree::a_combination_failing_at_the_root_lands_the_group ... ok";
const RUNNING_LINE: &str =
    "       Running unittests src/lib.rs (/home/boxd/aura-queue/target/debug/deps/aura_exec_tools-e12e)";

#[test]
fn long_lines_break_at_words_and_paths_under_their_text() {
    let cases: &[(&str, usize, &[&str])] = &[
        // The screenshot's test line keeps `ok` with its words, and goes
        // on under `test`, not at column 0. A name too long for a row of
        // its own breaks where it overflows rather than leave a short row.
        (
            TEST_LINE,
            48,
            &[
                "  test tree::a_combination_failing_at_the_root_l",
                "  ands_the_group ... ok",
            ],
        ),
        (
            TEST_LINE,
            70,
            &["  test tree::a_combination_failing_at_the_root_lands_the_group ... ok"],
        ),
        (
            "  test a_long_name_of_a_test ... ok",
            32,
            &["  test a_long_name_of_a_test ...", "  ok"],
        ),
        // A path breaks after a separator and goes on under `Running`.
        (
            RUNNING_LINE,
            60,
            &[
                "       Running unittests src/lib.rs (/home/boxd/aura-queue/",
                "       target/debug/deps/aura_exec_tools-e12e)",
            ],
        ),
        // A word wider than the row breaks by character.
        ("abcdefghijklmnop", 6, &["abcdef", "ghijkl", "mnop"]),
        // Whitespace that doesn't fit is where the row breaks.
        ("abc def ghi", 7, &["abc def", "ghi"]),
        ("abcd     efg", 5, &["abcd", "efg"]),
        // The hanging indent is at most half the width.
        (
            "            deep words here",
            16,
            &["            deep", "        words", "        here"],
        ),
        // Wide characters take their width.
        ("日本語の テキスト", 9, &["日本語の", "テキスト"]),
    ];
    for (line, width, rows) in cases {
        assert_eq!(wrapped(line, *width), *rows, "{line:?} at {width}");
    }
}

#[test]
fn every_row_fits_and_the_count_matches_the_rows() {
    let lines = [
        TEST_LINE,
        RUNNING_LINE,
        "abcdefghijklmnop",
        "abc def ghi",
        "            deep words here",
        "日本語の テキスト",
        "a::b::c::d::e::f::g::h",
        "C:\\Users\\boxd\\work\\target\\debug",
        "",
        "   ",
    ];
    for line in lines {
        for width in 1..80 {
            let rows = wrapped(line, width);
            assert_eq!(hang_row_count(&Line::from(line), width), rows.len());
            let text_width = unicode_width::UnicodeWidthStr::width(line);
            if text_width > width {
                let indent = hanging_indent(line, width);
                let count = row_count(line, width, width - indent);
                assert_eq!(count, rows.len(), "{line:?} at {width}");
                assert_eq!(row_starts(line, width, width - indent).len() + 1, count);
            }
            for row in &rows {
                let row_width = unicode_width::UnicodeWidthStr::width(row.as_str());
                assert!(row_width <= width.max(2), "{row:?} of {line:?} at {width}");
            }
        }
    }
}

#[test]
fn styles_carry_across_the_breaks() {
    let red = Style::default().fg(Color::Red);
    let line = Line::from(vec![
        Span::raw("  label "),
        Span::styled("a red value that wraps", red),
    ]);
    let rows = hang_wrap(line, 16);
    let texts: Vec<String> = rows.iter().map(text).collect();
    assert_eq!(texts, ["  label a red", "  value that", "  wraps"]);
    for row in &rows[1..] {
        assert_eq!(row.spans[0].content, "  ");
        assert!(row.spans[1..].iter().all(|span| span.style == red));
    }
}

/// `line` as two spans, its first half muted and the rest red.
fn two_styles(line: &str) -> Vec<Span<'static>> {
    let half = (0..=line.len() / 2)
        .rev()
        .find(|at| line.is_char_boundary(*at))
        .unwrap_or(0);
    vec![
        Span::styled(
            line[..half].to_string(),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(line[half..].to_string(), Style::default().fg(Color::Red)),
    ]
}

#[test]
fn a_led_line_counts_the_rows_it_draws() {
    let styles = [
        Style::default(),
        Style::default().fg(Color::DarkGray),
        Style::default().fg(Color::Red),
    ];
    for line in [TEST_LINE.trim_start(), RUNNING_LINE, "short", "", "x  y"] {
        for width in 1..90 {
            let rows = lead_rows(two_styles(line), 2, width);
            assert_eq!(
                lead_row_count(line, 2, width),
                rows.len(),
                "{line:?} at {width}"
            );
            let mut spans = rows.iter().flat_map(|row| row.spans.iter());
            assert!(
                spans.all(|span| styles.contains(&span.style)),
                "{line:?} at {width}"
            );
            if !line.is_empty() {
                let last = rows.last().and_then(|row| row.spans.last());
                assert_eq!(last.and_then(|span| span.style.fg), Some(Color::Red));
            }
            let whole = format!("  {line}");
            if width >= 4 {
                let trimmed = |rows: Vec<String>| -> Vec<String> {
                    rows.iter().map(|row| row.trim_end().to_string()).collect()
                };
                let drawn = trimmed(rows.iter().map(text).collect());
                assert_eq!(
                    drawn,
                    trimmed(wrapped(&whole, width)),
                    "{line:?} at {width}"
                );
            }
        }
    }
}
