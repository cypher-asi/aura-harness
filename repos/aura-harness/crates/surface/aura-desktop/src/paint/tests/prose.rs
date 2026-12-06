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

/// The layers of `Wavy AV text` laid out as a prose row, the cells
/// `selected` selected.
fn prose_selected(text: &mut TextSystem, selected: Range<u16>) -> (Layers, Palette) {
    let stage = Stage::new();
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 1));
    buffer.set_string(0, 0, "Wavy AV text", Style::default());
    for x in selected {
        buffer[(x, 0)].set_style(aura_ui_terminal::components::selected_cell_style(&theme));
    }
    let mut brush = Brush {
        text,
        metrics: Metrics::new(14.0),
        palette: stage.palette,
        origin: 0.0,
        corner: 0,
    };
    let cells = &buffer.content;
    let looks = brush.looks(cells);
    let mut out = Layers::default();
    let row = Row {
        cells,
        looks: &looks,
    };
    brush.prose(&mut out, &row, 0..12, &[]);
    (out, stage.palette)
}

#[test]
fn a_prose_row_selected_from_inside_a_word_keeps_every_glyph_where_it_was() {
    let mut text = TextSystem::new();
    let place = |q: &Quad| (q.x, q.y, q.w, q.h, q.u, q.v);
    let (plain, _) = prose_selected(&mut text, 0..0);
    let plain: Vec<_> = plain.over.iter().map(place).collect();
    for selected in [2..6, 6..7, 1..12] {
        let (lit, palette) = prose_selected(&mut text, selected.clone());
        let shown: Vec<_> = lit.over.iter().map(place).collect();
        assert_eq!(shown, plain, "{selected:?} selected");
        assert!(
            lit.under
                .iter()
                .any(|q| q.color == crate::geom::rgba(palette.accent)),
            "the selection is drawn behind it"
        );
    }
}
