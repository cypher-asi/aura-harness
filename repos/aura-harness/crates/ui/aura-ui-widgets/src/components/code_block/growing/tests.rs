use super::super::CodeBlock;
use super::*;
use crate::components::syntax::{noting_plain, wait_for_colors, LaterHere};

/// `n` lines of Rust, more than [`LATER_BYTES`] from about 60 on.
fn rust(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("    let growing_{i} = \"{i}\"; /* grows */"))
        .collect()
}

/// What [`CodeBlock`] draws for `lines` 80 columns wide, copyable, on a
/// thread that highlights before drawing.
fn at_once(lines: &[String], theme: &Theme) -> (Vec<Line<'static>>, Option<Range<usize>>) {
    let block = CodeBlock {
        language: "rust".to_string(),
        lines: lines.to_vec(),
    };
    block.layout(theme, 80, Some(false))
}

/// Draw `block` afresh into `out`, saying whether any of it was plain.
fn draw(
    block: &mut GrowingCodeBlock,
    out: &mut Vec<Line<'static>>,
    theme: &Theme,
) -> (Option<Range<usize>>, bool) {
    noting_plain(|| block.draw(out, 0, (&[], Some(false)), (theme, 80)))
}

fn text_of(lines: &[Line<'_>]) -> Vec<String> {
    (lines.iter())
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect()
}

#[test]
fn lines_arriving_a_few_at_a_time_are_highlighted_as_they_come() {
    let theme = Theme::cyber();
    let lines = rust(100);
    let whole = at_once(&lines, &theme);
    let _later = LaterHere::on();
    let mut block = GrowingCodeBlock::new("rust");
    let mut out = Vec::new();
    for line in &lines {
        block.push_line(line, &theme);
        let (_, plain) = draw(&mut block, &mut out, &theme);
        assert!(!plain);
    }
    assert_eq!(out, whole.0);
    assert_eq!(block.highlighted(), lines.len());
}

#[test]
fn many_lines_at_once_are_drawn_plain_until_another_thread_highlights_them() {
    let theme = Theme::cyber();
    let lines = rust(300);
    let whole = at_once(&lines, &theme);
    let later = LaterHere::on();
    let mut block = GrowingCodeBlock::new("rust");
    let mut out = Vec::new();
    for line in &lines[..200] {
        block.push_line(line, &theme);
    }
    let (button, plain) = draw(&mut block, &mut out, &theme);
    assert!(plain);
    assert_eq!(button, whole.1);
    assert_eq!(text_of(&out), text_of(&at_once(&lines[..200], &theme).0));
    // Lines arriving meanwhile wait behind the ones being highlighted.
    for line in &lines[200..] {
        block.push_line(line, &theme);
    }
    let mut drawn = draw(&mut block, &mut out, &theme);
    for _ in 0..3 {
        if !drawn.1 {
            break;
        }
        wait_for_colors();
        drawn = draw(&mut block, &mut out, &theme);
    }
    drop(later);
    assert_eq!((out, drawn), (whole.0, (whole.1, false)));
    assert_eq!(block.highlighted(), lines.len());
}

/// What a 2,000-line block costs a frame: drawn while it waits for its
/// colors, in the frame they arrive in, and afterwards; and its rows and
/// spans alone.
#[test]
#[ignore = "timings: run it optimized with --ignored --nocapture"]
fn the_costs_of_a_long_block() {
    use std::time::Instant;
    let ms = |started: Instant| started.elapsed().as_secs_f64() * 1000.0;
    let theme = Theme::cyber();
    let lines = rust(2000);
    let later = LaterHere::on();
    let mut block = GrowingCodeBlock::new("rust");
    for line in &lines {
        block.push_line(line, &theme);
    }
    let mut out = Vec::new();
    let started = Instant::now();
    let (_, plain) = draw(&mut block, &mut out, &theme);
    println!("first draw, handing the lines over: {:.2} ms", ms(started));
    let started = Instant::now();
    let (_, waiting) = draw(&mut block, &mut out, &theme);
    println!("a draw while waiting ({waiting}): {:.2} ms", ms(started));
    assert!(plain);
    wait_for_colors();
    let started = Instant::now();
    draw(&mut block, &mut out, &theme);
    println!("the draw the colors arrive in: {:.2} ms", ms(started));
    let started = Instant::now();
    draw(&mut block, &mut out, &theme);
    println!("a draw once colored: {:.2} ms", ms(started));
    drop(later);

    at_once(&lines, &theme);
    let started = Instant::now();
    at_once(&lines, &theme);
    println!(
        "the block closed, laid out from roles kept: {:.2} ms",
        ms(started)
    );
    let started = Instant::now();
    let spans: Vec<_> = lines.iter().map(|line| plain_spans(line, &theme)).collect();
    println!("plain spans of every line: {:.2} ms", ms(started));
    let frame = CodeBox::new("rust", 60, 80, Some(false));
    let started = Instant::now();
    let mut rows = Vec::new();
    for spans in &spans {
        frame.push_rows(&mut rows, spans, &theme);
    }
    println!("rows of every line: {:.2} ms", ms(started));
}
