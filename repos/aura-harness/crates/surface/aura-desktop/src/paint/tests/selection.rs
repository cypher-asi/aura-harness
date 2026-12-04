//! Selected text in the grid's cells, as the window paints it.

use super::*;
use aura_ui_terminal::components::select_cell;

#[test]
fn a_selected_cell_paints_black_text_on_the_accent() {
    let mut text = TextSystem::new();
    let mut stage = Stage::new();
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let dim = Style::default()
        .fg(TermColor::Rgb(128, 128, 128))
        .add_modifier(Modifier::DIM);
    stage.buffer.set_string(2, 1, "hi", dim);
    for x in 2..4 {
        select_cell(&mut stage.buffer[(x, 1)], &theme);
    }
    let mut painter = Painter::default();
    let scene = painter.paint_with(&stage.view(), &mut text);
    let [back, h, i] = scene.quads[..] else {
        panic!("a background and two glyphs: {:?}", scene.quads);
    };
    assert_eq!(back.fill, Fill::Solid);
    assert_eq!(back.color, rgba(stage.palette.accent), "the accent behind");
    for glyph in [h, i] {
        assert_eq!(glyph.fill, Fill::Mask);
        assert_eq!(
            glyph.color,
            rgba(stage.palette.on_text_selection),
            "black ink on it"
        );
    }
    assert_eq!(rgba(stage.palette.on_text_selection), [0, 0, 0, 255]);
}
