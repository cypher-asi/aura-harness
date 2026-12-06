use super::*;
use crate::text::Family;

const WHITE: [u8; 4] = [255, 255, 255, 255];

fn sans(bold: bool, italic: bool) -> Face {
    Face {
        family: Family::Sans,
        bold,
        italic,
    }
}

fn span(text: &str, face: Face, link: Option<usize>) -> RichSpan<'_> {
    RichSpan {
        text,
        face,
        color: WHITE,
        link,
        boxed: false,
    }
}

fn metrics(width: f32) -> RichMetrics {
    RichMetrics {
        size: 16.0,
        line_height: 21.0,
        width,
    }
}

fn plain(text: &str, width: f32) -> RichLayout {
    Measurer::new().rich(&[span(text, sans(false, false), None)], metrics(width))
}

#[test]
fn one_line_is_as_wide_as_its_text_measures() {
    let mut measurer = Measurer::new();
    let text = "Hello, rich text";
    let laid = measurer.rich(
        &[span(text, sans(false, false), None)],
        metrics(f32::INFINITY),
    );
    let measured = measurer.run_width(text, sans(false, false), 16.0);
    assert_eq!(laid.lines.len(), 1);
    assert!(
        (laid.width - measured).abs() < 0.5,
        "{} vs {measured}",
        laid.width
    );
    assert!((laid.height - 21.0).abs() < 0.01);
    assert_eq!(laid.lines[0].bytes, 0..text.len());
}

#[test]
fn a_narrow_width_wraps_at_word_boundaries_and_the_lines_cover_the_text() {
    let text = "alpha beta gamma delta epsilon zeta eta theta";
    let wide = plain(text, f32::INFINITY);
    let narrow = plain(text, wide.width / 3.0);
    assert!(narrow.lines.len() >= 3, "{} lines", narrow.lines.len());
    let (mut at, mut top) = (0, 0.0);
    for (index, line) in narrow.lines.iter().enumerate() {
        assert_eq!(
            line.bytes.start, at,
            "line {index} starts where the last ended"
        );
        assert!(line.width <= wide.width / 3.0 + 0.5);
        let starts_a_word = index == 0 || text.as_bytes()[line.bytes.start - 1] == b' ';
        assert!(starts_a_word, "line {index} breaks inside a word");
        assert!((line.top - top).abs() < 0.01);
        at = line.bytes.end;
        top += 21.0;
    }
    assert_eq!(at, text.len());
    assert!((narrow.height - top).abs() < 0.01);
}

#[test]
fn a_word_wider_than_the_line_breaks_inside_it() {
    let laid = plain("abcdefghijklmnopqrstuvwxyz", 40.0);
    assert!(laid.lines.len() > 1);
    assert!(laid.lines.iter().all(|line| line.width <= 40.5));
}

#[test]
fn line_breaks_start_new_lines_and_blank_lines_keep_their_height() {
    let laid = plain("one\n\nthree", f32::INFINITY);
    assert_eq!(laid.lines.len(), 3);
    assert_eq!(laid.lines[1].glyphs.len(), 0);
    assert_eq!(laid.lines[1].bytes, 4..4);
    assert_eq!(laid.lines[2].bytes, 5..10);
    assert!((laid.height - 63.0).abs() < 0.01);
}

#[test]
fn glyphs_run_left_to_right_and_keep_their_span() {
    let spans = [
        span("plain ", sans(false, false), None),
        span("bold ", sans(true, false), None),
        span("code ", Face::mono(false), None),
        span("link", sans(false, true), Some(3)),
    ];
    let laid = Measurer::new().rich(&spans, metrics(f32::INFINITY));
    assert_eq!(laid.text, "plain bold code link");
    let glyphs = laid.line_glyphs(&laid.lines[0]);
    assert!(glyphs.windows(2).all(|pair| pair[0].x < pair[1].x));
    for glyph in glyphs {
        let span = &laid.spans[glyph.metadata];
        assert!(span.bytes.contains(&glyph.start), "{glyph:?}");
    }
    assert_eq!(laid.spans[3].bytes, 16..20);
    let link = glyphs.iter().find(|glyph| glyph.start == 17).unwrap();
    let middle = (link.x + link.w / 2.0, 10.0);
    assert_eq!(laid.link_at(middle.0, middle.1), Some(3));
    let first = &glyphs[0];
    assert_eq!(laid.link_at(first.x + 1.0, 10.0), None);
    assert!(
        laid.span_at(first.x + 1.0, 30.0).is_none(),
        "below the line"
    );
}

#[test]
fn bytes_and_points_find_each_other() {
    let text = "Round trips between bytes and points, over several lines of text";
    let laid = plain(text, 150.0);
    assert!(laid.lines.len() > 1);
    for (byte, _) in text.char_indices() {
        let (line, x) = laid.caret(byte);
        let y = laid.lines[line].top + laid.lines[line].height / 2.0;
        assert_eq!(laid.byte_at(x + 0.1, y), byte, "byte {byte}");
    }
    let (last_line, end) = laid.caret(text.len());
    assert_eq!(last_line, laid.lines.len() - 1);
    assert!((end - laid.lines[last_line].width).abs() < 0.5);
    assert_eq!(laid.byte_at(10_000.0, 10_000.0), text.len(), "past the end");
    assert_eq!(laid.byte_at(-5.0, -5.0), 0, "before the start");
}

#[test]
fn no_text_is_one_empty_line() {
    let laid = Measurer::new().rich(&[], metrics(100.0));
    assert_eq!(laid.lines.len(), 1);
    assert_eq!(laid.caret(0), (0, 0.0));
    assert_eq!(laid.byte_at(3.0, 3.0), 0);
}

#[test]
fn a_link_on_one_line_is_one_run_over_its_glyphs() {
    let mut red = span("RUS207", sans(false, false), Some(0));
    red.color = [200, 0, 0, 255];
    let spans = [span("Ask ", sans(false, false), None), red];
    let laid = Measurer::new().rich(&spans, metrics(f32::INFINITY));
    let runs = laid.link_runs(0);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = runs[0];
    assert_eq!((run.line, run.color), (0, [200, 0, 0, 255]));
    let (_, start) = laid.caret(4);
    assert!((run.left - start).abs() < 0.5, "{run:?} from {start}");
    assert!(
        (run.right - laid.width).abs() < 0.5,
        "{run:?} to {}",
        laid.width
    );
    assert!(laid.link_runs(1).is_empty(), "no such link");
}

#[test]
fn a_wrapped_link_is_a_run_a_line() {
    let link = "alpha beta gamma delta epsilon zeta";
    let spans = [
        span("see ", sans(false, false), None),
        span(link, sans(false, false), Some(2)),
    ];
    let wide = Measurer::new().rich(&spans, metrics(f32::INFINITY));
    let narrow = Measurer::new().rich(&spans, metrics(wide.width / 3.0));
    let runs = narrow.link_runs(2);
    assert!(runs.len() >= 3, "{runs:?}");
    for (at, run) in runs.iter().enumerate() {
        assert_eq!(run.line, runs[0].line + at, "one run a line, in order");
        let line = &narrow.lines[run.line];
        assert!(run.left < run.right, "{run:?}");
        assert!(run.right <= line.width + 0.5, "{run:?} past its line");
    }
    assert_eq!(
        runs.last().map(|run| run.line),
        Some(narrow.lines.len() - 1)
    );
}
