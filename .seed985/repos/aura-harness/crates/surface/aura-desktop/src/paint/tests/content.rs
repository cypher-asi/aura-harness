//! Content-face runs whose color changes along the line, as a shimmer's
//! does, keep their glyphs where the plain line has them.

use super::*;
use crate::geom::Color;
use crate::grid;
use aura_ui_terminal::animation::{shimmer_pass_frames, shimmer_spans};
use aura_ui_terminal::{CellRun, RunKind};
use ratatui::text::{Line, Span};

const LABEL: &str = "Working";
const REST: &str = " on 1 active";
const MUTED: TermColor = TermColor::Rgb(120, 120, 120);
const LIGHT: TermColor = TermColor::Rgb(240, 240, 240);

/// Where a glyph is and which atlas pixels it shows: everything but its
/// color.
type Place = (i32, i32, u32, u32, u32, u32);

/// The glyph quads of `Working on 1 active` painted on row 0 as one
/// content run, `Working` shimmering on `frame` or plain.
fn glyphs(text: &mut TextSystem, frame: Option<usize>) -> Vec<Quad> {
    let mut stage = Stage::new();
    let muted = Style::default().fg(MUTED);
    let mut spans = match frame {
        Some(frame) => shimmer_spans(LABEL, frame, muted, (MUTED, LIGHT)),
        None => vec![Span::styled(LABEL, muted)],
    };
    spans.push(Span::styled(REST, muted));
    stage.buffer.set_line(0, 0, &Line::from(spans), COLS);
    let width = u16::try_from(LABEL.len() + REST.len()).unwrap_or(COLS);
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
    let mut painter = Painter::default();
    painter
        .paint_with(&view, text)
        .quads
        .iter()
        .copied()
        .filter(|quad| quad.fill != Fill::Solid)
        .collect()
}

fn places(quads: &[Quad]) -> Vec<Place> {
    quads
        .iter()
        .map(|q| (q.x, q.y, q.w, q.h, q.u, q.v))
        .collect()
}

#[test]
fn a_shimmering_content_run_keeps_the_plain_lines_layout_on_every_frame() {
    let mut text = TextSystem::new();
    let plain = places(&glyphs(&mut text, None));
    assert_eq!(
        plain.len(),
        (LABEL.to_string() + REST).replace(' ', "").len()
    );
    for frame in 0..shimmer_pass_frames(LABEL) + 4 {
        let shimmered = places(&glyphs(&mut text, Some(frame)));
        assert_eq!(shimmered, plain, "frame {frame}");
    }
}

#[test]
fn the_band_still_lights_the_glyphs_it_falls_on() {
    let mut text = TextSystem::new();
    let base = rgba(grid::color(MUTED, stage_fg()));
    let plain = glyphs(&mut text, None);
    assert!(plain.iter().all(|q| q.color == base), "{plain:?}");
    // The band one letter past the first, which it lights too.
    let lit = glyphs(&mut text, Some(2));
    assert_ne!(lit[0].color, base, "{lit:?}");
    assert!(
        lit[LABEL.len()..].iter().all(|q| q.color == base),
        "the rest stays muted: {lit:?}"
    );
}

fn stage_fg() -> Color {
    Stage::new().palette.fg
}
