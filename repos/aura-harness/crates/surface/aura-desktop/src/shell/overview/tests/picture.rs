//! What the overview draws: a thumbnail per desktop, and the accent
//! outline round the one in front only.

use super::*;
use crate::geom::rgba;

/// The frame's pixel at `at`, without its alpha.
fn pixel(stage: &mut Stage, at: (f32, f32)) -> [u8; 3] {
    let width = stage.shell.window.width as usize;
    let pixels = stage.pixels();
    let index = (at.1 as usize * width + at.0 as usize) * 4;
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

/// The middle of the top edge of the accent outline drawn round `slot`.
fn outline_top(stage: &Stage, slot: Rectangle) -> (f32, f32) {
    let line = crate::shapes::icon::line_width(&stage.shell.metrics);
    let ring = (2.0 * line).max(2.0);
    let top = (slot.y - ring - line).round();
    (slot.center_x(), top + ring / 2.0)
}

#[test]
fn every_desktop_gets_a_thumbnail_once_it_opens() {
    let mut stage = three_desktops();
    stage.open_overview();
    let overview = &stage.shell.overview;
    let size = overview.row.thumb;
    assert!(size.0 > 100 && size.1 > 50, "{size:?}");
    for tab in stage.shell.tabs.iter() {
        assert!(overview.thumbs.fits(tab.id, size), "desktop {}", tab.id);
    }
    let images = overview
        .scene
        .quads
        .iter()
        .filter(|q| q.fill == crate::scene::Fill::Image && (q.w, q.h) == size)
        .count();
    assert_eq!(images, 3, "a quad a thumbnail");
}

#[test]
fn the_desktop_in_front_is_outlined_in_the_accent() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.press_key(NamedKey::ArrowRight);
    stage.frames_for(Duration::from_millis(300));
    let accent = rgba(stage.shell.palette.accent);
    let accent = [accent[0], accent[1], accent[2]];
    for index in 0..3 {
        let at = outline_top(&stage, stage.slot(index));
        let drawn = pixel(&mut stage, at);
        assert_eq!(drawn == accent, index == 1, "slot {index}: {drawn:?}");
    }
}

#[test]
fn a_thumbnail_shows_its_desktop_shrunk() {
    let mut stage = three_desktops();
    stage.open_overview();
    let slot = stage.slot(0);
    // The desktop's page, not the backdrop, fills the thumbnail.
    let bg = rgba(stage.shell.palette.bg);
    let inside = pixel(&mut stage, (slot.x + 3.0, slot.y + slot.height - 3.0));
    let near = inside.iter().zip(bg).all(|(a, b)| a.abs_diff(b) <= 24);
    assert!(near, "{inside:?} against {bg:?}");
    let backdrop = pixel(&mut stage, (slot.x - 30.0, slot.center_y()));
    assert_ne!(backdrop, inside);
}

#[test]
fn opening_zooms_the_outline_from_the_whole_desktop_to_its_slot() {
    let mut stage = three_desktops();
    stage.click(Hit::Overview, MouseButton::Left);
    let area = stage.shell.overview_area();
    stage.frames_for(Duration::from_millis(16));
    let early = stage.shell.overview.openness(stage.now);
    assert!(early > 0.0 && early < 1.0, "{early}");
    assert!(stage.shell.dirty(), "frames while it moves");
    stage.frames_for(Duration::from_millis(300));
    let slot = stage.slot(0);
    assert!(slot.width < area.width * 0.3);
}
