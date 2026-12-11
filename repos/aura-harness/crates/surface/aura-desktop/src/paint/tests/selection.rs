//! Selected text in the grid's cells, as the window paints it: in the
//! selection's colors, and nowhere else than unselected.

use super::*;
use aura_ui_terminal::components::selected_cell_style;
use aura_ui_terminal::{CellRun, RunKind};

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
        stage.buffer[(x, 1)].set_style(selected_cell_style(&theme));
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

#[test]
fn a_selected_shimmer_sweeps_in_the_selection_ink() {
    let mut text = TextSystem::new();
    let mut stage = Stage::new();
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let muted = Style::default().fg(TermColor::Rgb(128, 128, 128));
    stage.buffer.set_string(0, 0, "Running", muted);
    for x in 0..3 {
        stage.buffer[(x, 0)].set_style(selected_cell_style(&theme));
    }
    let runs = [CellRun {
        y: 0,
        x: 0,
        width: 7,
        kind: RunKind::Shimmer {
            hi: TermColor::Rgb(250, 250, 250),
        },
    }];
    let view = View {
        content: &runs,
        ..stage.view()
    };
    let quads = Painter::default()
        .paint_with(&view, &mut text)
        .quads
        .clone();
    let ink = rgba(stage.palette.on_text_selection);
    let mut sweeps: Vec<(i32, [u8; 4], [u8; 4])> = (quads.iter())
        .filter_map(|quad| match quad.motion {
            Motion::Shimmer { base, hi, .. } => Some((quad.x, base, hi)),
            _ => None,
        })
        .collect();
    assert_eq!(sweeps.len(), 7, "a glyph a letter: {sweeps:?}");
    sweeps.sort_by_key(|(x, ..)| *x);
    for (column, (_, base, hi)) in sweeps.into_iter().enumerate() {
        if column < 3 {
            assert_eq!((base, hi), (ink, ink), "selected, column {column}");
        } else {
            assert_ne!(base, ink, "unselected, column {column}");
            assert_eq!(hi, [250, 250, 250, 255], "its band, column {column}");
        }
    }
}

/// A panel item's words, one content run on row 0.
const WORDS: &str = "Wavy text, kerned AV";

/// Where a glyph is and which atlas pixels it shows: everything but its
/// color.
type Place = (i32, i32, u32, u32, u32, u32);

/// The quads of [`WORDS`] painted as a content run, the cells `selected`
/// selected.
fn content_quads(text: &mut TextSystem, selected: Range<u16>) -> (Vec<Quad>, Palette) {
    let mut stage = Stage::new();
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let muted = Style::default().fg(TermColor::Rgb(150, 150, 150));
    stage.buffer.set_string(0, 0, WORDS, muted);
    for x in selected {
        stage.buffer[(x, 0)].set_style(selected_cell_style(&theme));
    }
    let width = u16::try_from(WORDS.len()).unwrap_or(COLS);
    let content = [CellRun {
        y: 0,
        x: 0,
        width,
        kind: RunKind::Content,
    }];
    let view = View {
        content: &content,
        ..stage.view()
    };
    let quads = Painter::default().paint_with(&view, text).quads.clone();
    (quads, stage.palette)
}

fn places(quads: &[Quad]) -> Vec<Place> {
    quads
        .iter()
        .filter(|q| q.fill != Fill::Solid)
        .map(|q| (q.x, q.y, q.w, q.h, q.u, q.v))
        .collect()
}

#[test]
fn a_partly_selected_content_run_keeps_every_glyph_where_it_was() {
    let mut text = TextSystem::new();
    let (plain, _) = content_quads(&mut text, 0..0);
    // From inside `Wavy` to inside `kerned`, as a drag leaves it.
    for selected in [2..14, 0..5, 13..20, 0..20] {
        let (lit, _) = content_quads(&mut text, selected.clone());
        assert_eq!(places(&lit), places(&plain), "{selected:?} selected");
    }
}

#[test]
fn the_highlight_is_behind_the_selected_glyphs_and_no_others() {
    let mut text = TextSystem::new();
    let (quads, palette) = content_quads(&mut text, 2..14);
    let fills: Vec<&Quad> = quads
        .iter()
        .filter(|q| q.fill == Fill::Solid && q.color == rgba(palette.accent))
        .collect();
    assert!(!fills.is_empty(), "the selection is drawn: {quads:?}");
    let ink = rgba(palette.on_text_selection);
    let glyphs: Vec<&Quad> = quads.iter().filter(|q| q.fill != Fill::Solid).collect();
    let lit = glyphs.iter().filter(|q| q.color == ink).count();
    assert!(lit > 0 && lit < glyphs.len(), "{glyphs:?}");
    for glyph in glyphs {
        let middle = glyph.x + i32::try_from(glyph.w / 2).unwrap_or(0);
        let behind = fills
            .iter()
            .any(|fill| fill.x <= middle && middle < fill.right());
        assert_eq!(
            behind,
            glyph.color == ink,
            "{glyph:?} against the highlight {fills:?}"
        );
    }
}

#[test]
fn a_selection_leaves_the_room_a_content_run_may_run_on_to() {
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let room = |selected: Range<u16>| {
        let mut stage = Stage::new();
        stage.buffer.set_string(0, 0, "AURA    +", Style::default());
        for x in selected {
            stage.buffer[(x, 0)].set_style(selected_cell_style(&theme));
        }
        let cells = &stage.buffer.content[..usize::from(COLS)];
        let looks: Vec<_> = cells
            .iter()
            .map(|cell| brush::Look::of(cell, stage.palette))
            .collect();
        let row = Row {
            cells,
            looks: &looks,
        };
        brush::room_after(&row, &(0..4), usize::from(COLS))
    };
    assert_eq!(room(0..0), 7);
    for selected in [0..2, 2..6, 4..8, 0..9] {
        assert_eq!(room(selected.clone()), 7, "{selected:?} selected");
    }
}
