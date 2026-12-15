//! The zoom, on a fixed clock: the desktop in front scaled down into
//! its slot as the overview opens, the row scaled with it, and the
//! desktop picked scaled back up as it closes.

use super::*;
use crate::scene::{Fill, Zoom};
use aura_ui::design::FOLD_MOTION;
use zui::motion::{Easing, MotionSpec};

/// The scene's zooms after a frame: the live desktop's and the row's.
fn zooms(stage: &Stage) -> [Option<Zoom>; 2] {
    stage.shell.overview.scene.zooms
}

/// Where the live desktop is drawn, while it is scaled.
fn live_rect(stage: &Stage) -> Option<Rectangle> {
    zooms(stage)[0].map(|zoom| zoom.to.rect())
}

fn openness(stage: &Stage) -> f32 {
    stage.shell.overview.openness(stage.now)
}

fn inside(inner: Rectangle, outer: Rectangle) -> bool {
    inner.x >= outer.x - 0.01
        && inner.y >= outer.y - 0.01
        && inner.x + inner.width <= outer.x + outer.width + 0.01
        && inner.y + inner.height <= outer.y + outer.height + 0.01
}

/// The same rectangle, but for the 256ths of a pixel a zoom keeps.
fn near(a: Rectangle, b: Rectangle) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() < 0.01;
    close(a.x, b.x) && close(a.y, b.y) && close(a.width, b.width) && close(a.height, b.height)
}

/// The width the live desktop is drawn at, a display's frame apart,
/// for as long as it is scaled.
fn widths_while_zoomed(stage: &mut Stage) -> Vec<f32> {
    let mut widths = Vec::new();
    for _ in 0..30 {
        stage.frames_for(Duration::from_millis(16));
        if !stage.shell.overview.shown() {
            break;
        }
        match live_rect(stage) {
            Some(rect) => widths.push(rect.width),
            None => break,
        }
    }
    widths
}

#[test]
fn opening_scales_the_desktop_from_the_whole_area_into_its_slot() {
    let mut stage = three_desktops();
    stage.click(Hit::Overview, MouseButton::Left);
    let area = stage.shell.overview_area();
    let start = live_rect(&stage).expect("scaled as it opens");
    assert!(
        near(start, area),
        "it starts as the whole desktop: {start:?}"
    );

    stage.frames_for(Duration::from_millis(16));
    let [Some(live), Some(row)] = zooms(&stage) else {
        panic!("both zooms while opening: {:?}", zooms(&stage));
    };
    let to = live.to.rect();
    assert!(inside(to, area) && to.width < area.width, "{to:?}");
    assert!(to.width > stage.slot(0).width, "not in its slot yet");
    assert!(near(live.from.rect(), area), "drawn from the whole area");
    assert_eq!(live.clip, live.to, "cut to where it is drawn");
    assert_eq!(row.to, live.to, "the row's slot is where the desktop is");
    assert!(
        near(row.from.rect(), stage.slot(0)),
        "the row scales round it"
    );
    let scene = &stage.shell.overview.scene;
    let page = scene.quads[live.first as usize];
    let window = stage.shell.painter.scene();
    assert_eq!(page.color, window.background, "the live desktop's page");
    assert_eq!((page.w, page.h), (window.width, window.height));

    let widths = widths_while_zoomed(&mut stage);
    assert!(widths.len() >= 5, "a frame each refresh: {widths:?}");
    assert!(
        widths.windows(2).all(|pair| pair[1] < pair[0]),
        "{widths:?}"
    );
    assert!(widths[0] < to.width);
    assert!(stage.shell.overview.is_at_rest_open(stage.now));
    assert_eq!(zooms(&stage), [None, None], "at rest nothing is scaled");
}

#[test]
fn at_rest_the_desktop_in_front_is_its_thumbnail_again() {
    let mut stage = three_desktops();
    stage.open_overview();
    let slot = stage.slot(0);
    let scene = &stage.shell.overview.scene;
    let at_slot = |quad: &&crate::scene::Quad| {
        quad.fill == Fill::Image && (quad.x, quad.y) == (slot.x as i32, slot.y as i32)
    };
    assert_eq!(scene.quads.iter().filter(at_slot).count(), 1);
    assert!(scene.picture.is_none(), "no live desktop under the row");
}

#[test]
fn closing_scales_the_desktop_picked_back_up_from_its_slot() {
    let mut stage = three_desktops();
    stage.open_overview();
    let slot = stage.slot(2);
    stage.click_at(middle(slot));
    assert_eq!(stage.front(), 2);
    stage.frames_for(Duration::from_millis(16));
    let [Some(live), Some(row)] = zooms(&stage) else {
        panic!("both zooms while closing: {:?}", zooms(&stage));
    };
    assert_eq!(stage.slot(2), slot, "the row holds still as it closes");
    assert!(
        near(row.from.rect(), slot),
        "it grows out of the slot it is in"
    );
    let area = stage.shell.overview_area();
    let to = live.to.rect();
    let between = |a: f32, b: f32, x: f32| a.min(b) - 0.01 <= x && x <= a.max(b) + 0.01;
    assert!(
        between(slot.center_x(), area.center_x(), to.center_x()),
        "{to:?}"
    );
    assert!(to.width > slot.width && to.width < area.width, "{to:?}");

    let widths = widths_while_zoomed(&mut stage);
    assert!(widths.len() >= 5, "a frame each refresh: {widths:?}");
    assert!(
        widths.windows(2).all(|pair| pair[1] > pair[0]),
        "{widths:?}"
    );
    assert!(!stage.shell.overview.shown());
    assert_eq!(stage.front(), 2, "the desktop picked is in front");
}

#[test]
fn turning_round_midway_goes_back_from_where_it_got_to() {
    let mut stage = three_desktops();
    stage.click(Hit::Overview, MouseButton::Left);
    stage.frames_for(ZOOM_MOTION.duration / 2);
    let opened = openness(&stage);
    assert!(opened > 0.2 && opened < 0.9, "{opened}");

    stage.press_key(NamedKey::Escape);
    assert!(!stage.shell.overview.is_open());
    assert!((openness(&stage) - opened).abs() < 1e-3, "no jump closing");
    stage.frames_for(Duration::from_millis(16));
    let closed_some = openness(&stage);
    assert!(closed_some < opened && closed_some > 0.0, "{closed_some}");

    stage.click(Hit::Overview, MouseButton::Left);
    assert!(stage.shell.overview.is_open());
    assert!(
        (openness(&stage) - closed_some).abs() < 1e-3,
        "no jump opening"
    );
    stage.frames_for(Duration::from_millis(16));
    assert!(openness(&stage) > closed_some);
    stage.frames_for(SETTLE);
    assert!(stage.shell.overview.is_at_rest_open(stage.now));
}

/// The zoom takes 350 ms on cubic ease-in-out both ways, on a fixed
/// clock: it starts gently, is halfway at half its time, lands gently,
/// and closing runs the same curve back. The glide stays on the fold's
/// quicker motion.
#[test]
fn the_zoom_eases_in_and_out_over_its_own_longer_motion() {
    let spec = MotionSpec::new(Duration::from_millis(350), Easing::CubicInOut);
    assert_eq!(ZOOM_MOTION, spec);
    let length = ZOOM_MOTION.duration;
    let mut stage = three_desktops();
    assert_eq!(stage.shell.overview.glide.spec(), FOLD_MOTION);

    stage.click(Hit::Overview, MouseButton::Left);
    let start = stage.now;
    let overview = &stage.shell.overview;
    let at = |share: f64| overview.openness(start + length.mul_f64(share));
    assert!(at(0.1) < 0.02, "a gentle start: {}", at(0.1));
    assert!((at(0.5) - 0.5).abs() < 0.02, "halfway: {}", at(0.5));
    assert!(at(0.9) > 0.97, "nearly there: {}", at(0.9));
    assert!(!overview.is_at_rest_open(start + length.mul_f64(0.9)));
    assert!(overview.is_at_rest_open(start + length));
    let opening = [at(0.25), at(0.75)];

    stage.frames_for(length);
    stage.press_key(NamedKey::Escape);
    let start = stage.now;
    let overview = &stage.shell.overview;
    let at = |share: f64| overview.openness(start + length.mul_f64(share));
    assert!(at(0.1) > 0.98, "a gentle start back: {}", at(0.1));
    assert!((at(0.5) - 0.5).abs() < 0.02, "halfway back: {}", at(0.5));
    let closing = [1.0 - at(0.25), 1.0 - at(0.75)];
    for (opened, closed) in opening.into_iter().zip(closing) {
        assert!((opened - closed).abs() < 1e-3, "{opened} {closed}");
    }
    assert!(overview.presence.is_visible(start + length.mul_f64(0.9)));
    assert!(!overview.presence.is_visible(start + length));
}

#[test]
fn the_first_frame_of_opening_is_the_desktop_as_it_was() {
    let mut stage = three_desktops();
    let before = stage.pixels();
    stage.click(Hit::Overview, MouseButton::Left);
    let opening = stage.pixels();
    let (width, height) = (stage.shell.window.width, stage.shell.window.height);
    let bar = crate::tab_bar::height(&stage.shell.metrics);
    // Inside the window's edges the desktop is drawn at its own size.
    let edge = 8.0;
    let (left, right) = (edge as usize, (width - edge) as usize);
    let (top, bottom) = ((bar + edge) as usize, (height - edge) as usize);
    let mut apart = Vec::new();
    for y in top..bottom {
        for x in left..right {
            let at = (y * width as usize + x) * 4;
            let gap = (0..3)
                .map(|c| before[at + c].abs_diff(opening[at + c]))
                .max();
            if gap > Some(1) {
                apart.push((x, y));
            }
        }
    }
    assert!(
        apart.is_empty(),
        "{} pixels apart: {:?}",
        apart.len(),
        apart.first()
    );
}
