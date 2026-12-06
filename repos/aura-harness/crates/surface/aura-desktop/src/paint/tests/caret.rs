//! The search row's caret is painted as the chat input's: a 2px bar in
//! the foreground color, inset 2px from its row's top and bottom, after
//! the text before it as that text is set.

use super::*;
use aura_ui_terminal::{CellRun, RunKind};

/// The solid quads of `scene`.
fn solids(scene: &Scene) -> Vec<Quad> {
    scene
        .quads
        .iter()
        .copied()
        .filter(|quad| quad.fill == Fill::Solid)
        .collect()
}

#[test]
fn a_caret_is_a_thin_bar_with_nothing_cut_out() {
    let mut text = TextSystem::new();
    let mut stage = Stage::new();
    stage.buffer.set_string(0, 2, "ab", Style::default());
    let mut painter = Painter::default();
    let without = painter.paint_with(&stage.view(), &mut text).quads.len();
    stage.cursor = Some(Cursor::Caret(Position::new(1, 2)));
    let scene = painter.paint_with(&stage.view(), &mut text);
    assert_eq!(scene.quads.len(), without + 1, "the bar alone, no cut-out");
    let bars = solids(scene);
    let [bar] = bars.as_slice() else {
        panic!("one bar: {bars:?}");
    };
    // Column 1 of row 2: the row runs from 74 to 92, a cell 18 tall.
    assert_eq!((bar.x, bar.y, bar.w, bar.h), (8, 76, 2, 14));
    assert_eq!(bar.color, rgba(stage.palette.fg));

    // Off the grid, there is no caret to draw.
    stage.cursor = Some(Cursor::Caret(Position::new(COLS, 0)));
    assert_eq!(
        painter.paint_with(&stage.view(), &mut text).quads.len(),
        without
    );
}

#[test]
fn a_caret_after_a_content_run_stands_after_its_glyphs() {
    let mut text = TextSystem::new();
    let mut stage = Stage::new();
    let word = "working";
    stage.buffer.set_string(0, 0, word, Style::default());
    let end = u16::try_from(word.len()).unwrap_or(COLS);
    let content = [CellRun {
        y: 0,
        x: 0,
        width: end,
        kind: RunKind::Content,
    }];
    stage.cursor = Some(Cursor::Caret(Position::new(end, 0)));
    let view = View {
        content: &content,
        ..stage.view()
    };
    let mut painter = Painter::default();
    let scene = painter.paint_with(&view, &mut text);
    let glyphs_end = scene
        .quads
        .iter()
        .filter(|quad| quad.fill != Fill::Solid)
        .map(Quad::right)
        .max()
        .expect("the word's glyphs");
    let bars = solids(scene);
    let [bar] = bars.as_slice() else {
        panic!("one bar: {bars:?}");
    };
    #[allow(clippy::cast_possible_truncation)]
    let column = (f32::from(end) * view.metrics.cell.width).round() as i32;
    assert!(
        bar.x >= glyphs_end - 1 && bar.x <= glyphs_end + 2,
        "right after the last glyph at {glyphs_end}: {bar:?}"
    );
    assert!(
        bar.x < column,
        "left of the grid column {column}, as the word sets narrower: {bar:?}"
    );
}
