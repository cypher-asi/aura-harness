//! Prose rows with inline code.

use super::*;

/// `xx ` in the prose face, `xx` of inline code, ` xx` in the prose
/// face, laid out as a prose row; the code selected with `reversed`.
fn prose_with_code(text: &mut TextSystem, reversed: bool) -> Layers {
    let stage = Stage::new();
    let mut code = Style::default().bg(TermColor::Rgb(38, 38, 38));
    if reversed {
        code = code.add_modifier(Modifier::REVERSED);
    }
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 1));
    buffer.set_string(0, 0, "xx ", Style::default());
    buffer.set_string(3, 0, "xx", code);
    buffer.set_string(5, 0, " xx", Style::default());
    let mut brush = Brush {
        text,
        metrics: Metrics::new(14.0),
        palette: stage.palette,
        origin: 0.0,
        corner: 0,
        above: &[],
        below: &[],
        square_left: false,
        square_right: false,
    };
    let cells = &buffer.content;
    let looks = brush.looks(cells);
    let mut out = Layers::default();
    brush.prose(
        &mut out,
        &Row {
            cells,
            looks: &looks,
        },
        0..8,
        std::slice::from_ref(&(3..5)),
    );
    out
}

#[test]
fn inline_code_sits_on_the_texts_baseline_on_a_background_inside_the_row() {
    let mut text = TextSystem::new();
    let out = prose_with_code(&mut text, false);
    let row = 18;
    let [chip] = out.under[..] else {
        panic!("only the code's background: {:?}", out.under);
    };
    assert!(chip.y > 0 && chip.bottom() <= row, "{chip:?}");
    assert!(chip.h < 16, "shorter than the row: {chip:?}");

    // Every x, monospace or not, ends on the same baseline.
    assert_eq!(out.over.len(), 6, "{:?}", out.over);
    let baseline = out.over[0].bottom();
    assert!(
        out.over.iter().all(|q| q.bottom() == baseline),
        "{:?}",
        out.over
    );
    let code: Vec<&Quad> = out
        .over
        .iter()
        .filter(|q| chip.x <= q.x && q.right() <= chip.right())
        .collect();
    assert_eq!(code.len(), 2, "the code's glyphs are on it");
    for glyph in code {
        assert!(
            chip.y < glyph.y && glyph.bottom() < chip.bottom(),
            "{glyph:?}"
        );
    }
}

#[test]
fn selected_inline_code_is_highlighted_across_the_row() {
    let mut text = TextSystem::new();
    let out = prose_with_code(&mut text, true);
    let [highlight] = out.under[..] else {
        panic!("only the selection: {:?}", out.under);
    };
    assert_eq!((highlight.y, highlight.h), (0, 18));
}
