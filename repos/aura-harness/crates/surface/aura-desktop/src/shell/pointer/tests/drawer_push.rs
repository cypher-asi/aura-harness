//! The native chat rides on the to-do drawer under it: as the drawer
//! opens or closes, the chat's bottom edge stays on the drawer's top
//! border, frame by frame on the one fold motion. A chat at its end
//! keeps its newest message the runway over the border the whole way,
//! the runway half the body as drawn, and is still at its end after; one scrolled up starts exactly where it was
//! and is never drawn over the drawer. Each check reads the painted
//! frame: the border's stroke as the scene has it, the chat as its
//! painter last drew it.

use super::fold_motion::header_button;
use super::native_edges::{body, view, with_notes};
use super::support::cell_point;
use super::*;
use crate::geom::Point;
use crate::scene::Fill;
use aura_ui::design::FOLD;

/// What one frame of the drawer moving showed.
#[derive(Debug, Clone, Copy)]
struct Sample {
    /// The top of the drawer's top border, as painted
    border: i32,
    /// The bottom of the newest block, when it shows
    end: Option<f32>,
    /// The chat's top and bottom edges, as painted
    top: f32,
    bottom: f32,
    /// Whether a pixel under the border's stroke is the chat's
    over_drawer: bool,
}

/// The column of pixels the border is read in: the middle of the
/// body's second column.
#[allow(clippy::cast_possible_truncation)]
fn column(stage: &Stage) -> i32 {
    cell_point(stage, body(stage).x + 1, 0).x as i32
}

/// The top of the first horizontal stroke painted under the top of the
/// chat's body: the line between the chat and the drawer.
#[allow(clippy::cast_possible_truncation)]
pub(super) fn border(stage: &Stage) -> i32 {
    let x = column(stage);
    let below = cell_point(stage, 0, body(stage).y).y as i32;
    let quads = stage.shell.painter.scene().quads.iter();
    quads
        .filter(|quad| quad.fill == Fill::Solid && quad.h <= 2 && quad.y > below)
        .filter(|quad| quad.x <= x && x < quad.x.saturating_add_unsigned(quad.w))
        .map(|quad| quad.y)
        .min()
        .expect("the drawer's border is painted")
}

/// The id of the newest block of the chat.
fn newest(stage: &Stage) -> u64 {
    view(stage).doc.blocks.last().expect("a block").id
}

#[allow(clippy::cast_precision_loss)]
fn sample(stage: &Stage) -> Sample {
    let chat = stage.shell.painter.chat();
    let border = border(stage);
    let under = Point::new(column(stage) as f32, border as f32 + 2.5);
    Sample {
        border,
        end: chat.bottom_of(newest(stage)),
        top: chat.body().0,
        bottom: chat.body().1,
        over_drawer: chat.covers(under),
    }
}

/// Click the drawer's fold toggle, sampling the frame before the click,
/// as it lands, a third and two thirds of `FOLD` on, and once it is
/// over. `probe` is read at each sample too.
fn fold_drawer<T>(stage: &mut Stage, probe: impl Fn(&Stage) -> T) -> Vec<(Sample, T)> {
    let at = header_button(stage, "TO-DO", 0);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let mut seen = vec![(sample(stage), probe(stage))];
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    for step in [Duration::ZERO, FOLD / 3, FOLD / 3, FOLD] {
        stage.now += step;
        stage.draw();
        seen.push((sample(stage), probe(stage)));
    }
    seen
}

/// Fails unless the border moved smoothly from where it was: still as
/// the click lands, part way part way, and somewhere new once over.
fn assert_border_moves(seen: &[Sample], label: &str) {
    let borders: Vec<i32> = seen.iter().map(|sample| sample.border).collect();
    let [before, landed, third, two_thirds, after] = borders[..] else {
        panic!("{label}: five samples");
    };
    assert!(before.abs_diff(landed) <= 1, "{label}: jumped {borders:?}");
    assert_ne!(before, after, "{label}: the drawer did not move");
    for middle in [third, two_thirds] {
        let between = before.min(after) < middle && middle < before.max(after);
        assert!(between, "{label}: not part way {borders:?}");
    }
}

/// Fails unless the chat's edge sits on the border and never reaches
/// under its stroke.
fn assert_on_the_border(sample: &Sample, label: &str) {
    #[allow(clippy::cast_precision_loss)]
    let border = sample.border as f32;
    assert!(
        (sample.bottom - border).abs() <= 1.0,
        "{label}: the chat ends at {}, the border at {border}",
        sample.bottom
    );
    assert!(!sample.over_drawer, "{label}: the chat over the drawer");
}

#[test]
fn a_chat_at_its_end_rides_on_the_drawer_closing_and_opening() {
    let mut stage = with_notes(true);
    assert!(view(&stage).following, "at the end");
    for round in ["close", "open"] {
        let seen: Vec<Sample> = fold_drawer(&mut stage, |_| ())
            .into_iter()
            .map(|(s, ())| s)
            .collect();
        assert_border_moves(&seen, round);
        // The newest block keeps the chat's runway over the border.
        for (k, sample) in seen.iter().enumerate() {
            let label = format!("{round} sample {k}");
            assert_on_the_border(sample, &label);
            let end = sample.end.expect("the newest block shows");
            let runway = (sample.bottom - sample.top) / 2.0;
            #[allow(clippy::cast_precision_loss)]
            let off = end + runway - sample.border as f32;
            assert!(
                off.abs() <= 1.0,
                "{label}: the newest block {off} px off the runway over the border"
            );
        }
        assert!(view(&stage).following, "{round}: still at the end");
    }
}

/// The top of block `id` as last painted.
fn top_of(stage: &Stage, id: u64) -> Option<f32> {
    stage.shell.painter.chat().top_of(id)
}

#[test]
fn a_chat_scrolled_up_moves_from_where_it_was_and_stays_off_the_drawer() {
    let mut stage = with_notes(true);
    stage.shell.tabs.front_mut().tui.scroll_up(12);
    stage.draw();
    stage.draw();
    assert!(!view(&stage).following, "scrolled up");
    for round in ["close", "open"] {
        // A block in the middle of the body before the click.
        let shown = stage.shell.painter.chat().painted_spots();
        let id = shown.get(shown.len() / 2).expect("blocks show").0;
        let seen = fold_drawer(&mut stage, |stage| top_of(stage, id));
        let samples: Vec<Sample> = seen.iter().map(|(sample, _)| *sample).collect();
        assert_border_moves(&samples, round);
        for (k, (sample, _)) in seen.iter().enumerate() {
            assert_on_the_border(sample, &format!("{round} sample {k}"));
        }
        let (before, landed) = (seen[0].1, seen[1].1);
        let (before, landed) = (before.expect("shown"), landed.expect("still shown"));
        assert!(
            (before - landed).abs() <= 1.0,
            "{round}: block {id} jumped from {before} to {landed} as the click landed"
        );
        let after = seen[4].1;
        stage.now += FOLD;
        stage.draw();
        assert_eq!(top_of(&stage, id), after, "{round}: settled once over");
        assert!(!view(&stage).following, "{round}: still scrolled up");
    }
}
