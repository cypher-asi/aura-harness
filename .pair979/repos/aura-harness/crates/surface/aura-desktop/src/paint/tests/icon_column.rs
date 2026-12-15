//! A row's one-column mark in a centred-icon run (`RunKind::CentredIcon`:
//! an agent's dot, a `#`) is painted in the middle of the two-cell icon column, where a Carbon
//! icon such as the fold chevron is: their inked centres line up.

use super::*;
use aura_ui_terminal::{CellRun, RunKind};

/// The middle of what row `y` of the grid inks across, in window pixels,
/// the background left out.
fn inked_centre(pixels: &[u8], width: usize, bg: [u8; 4], y: u16) -> f32 {
    // The grid's rows are 18 px from y 38.
    let top = 38 + usize::from(y) * 18;
    let mut xs = Vec::new();
    for py in top..top + 18 {
        for px in 0..width {
            let at = (py * width + px) * 4;
            let pixel = &pixels[at..at + 3];
            let off: u32 = pixel
                .iter()
                .zip(&bg)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            if off > 120 {
                xs.push(px);
            }
        }
    }
    let (Some(&left), Some(&right)) = (xs.iter().min(), xs.iter().max()) else {
        panic!("row {y} inks nothing");
    };
    #[allow(clippy::cast_precision_loss)]
    let centre = (left + right + 1) as f32 / 2.0;
    centre
}

#[test]
fn a_marked_mark_lines_up_with_the_chevron_in_the_icon_column() {
    let mut text = TextSystem::new();
    let mut stage = Stage::new();
    let white = Style::default().fg(TermColor::Rgb(230, 230, 230));
    stage
        .buffer
        .set_string(1, 0, aura_ui::icon::Icon::FoldOpen.hosted(), white);
    stage.buffer.set_string(1, 1, "●", white);
    stage.buffer.set_string(1, 2, "#", white);
    for y in [1, 2] {
        stage.runs.push(CellRun {
            y,
            x: 1,
            width: 1,
            kind: RunKind::CentredIcon,
        });
    }
    stage.buffer.set_string(1, 3, "#", white);
    let mut painter = Painter::default();
    let scene = painter.paint_with(&stage.view(), &mut text).clone();
    let mut pixels = Vec::new();
    raster::paint(&scene, text.atlas(), &mut pixels);
    let width = scene.width as usize;
    let bg = crate::geom::rgba(stage.palette.bg);
    let chevron = inked_centre(&pixels, width, bg, 0);
    // The icon column is cells 1 and 2, 8.4 to 25.2: its middle is 16.8.
    assert!((chevron - 16.8).abs() <= 1.0, "the chevron at {chevron}");
    for (y, what) in [(1, "the dot"), (2, "the #")] {
        let centre = inked_centre(&pixels, width, bg, y);
        assert!(
            (centre - chevron).abs() <= 1.0,
            "{what} at {centre}, the chevron at {chevron}"
        );
    }
    let unmarked = inked_centre(&pixels, width, bg, 3);
    assert!(
        (unmarked - 12.6).abs() <= 1.0,
        "an unmarked # keeps its cell: {unmarked}"
    );
}
