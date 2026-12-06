//! What the overview draws: a thumbnail per desktop, the one in front
//! larger than the others, and no outline round it.

use super::*;
use crate::geom::rgba;
use crate::scene::{Fill, Quad};

/// The frame's pixel at `at`, without its alpha.
fn pixel(stage: &mut Stage, at: (f32, f32)) -> [u8; 3] {
    let width = stage.shell.window.width as usize;
    let pixels = stage.pixels();
    let index = (at.1 as usize * width + at.0 as usize) * 4;
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

fn size_of(rect: Rectangle) -> (u32, u32) {
    (rect.width as u32, rect.height as u32)
}

/// The scene's image quads `size` big.
fn images(stage: &Stage, size: (u32, u32)) -> Vec<Quad> {
    let scene = &stage.shell.overview.scene;
    let sized = |quad: &&Quad| quad.fill == Fill::Image && (quad.w, quad.h) == size;
    scene.quads.iter().filter(sized).copied().collect()
}

/// Three desktops in the open overview, the second in front and every
/// thumbnail made.
fn second_in_front() -> Stage {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.press_key(NamedKey::ArrowRight);
    stage.frames_for(SETTLE);
    assert_eq!(stage.front(), 1);
    stage
}

#[test]
fn every_desktop_gets_a_thumbnail_once_it_opens() {
    let mut stage = three_desktops();
    stage.open_overview();
    let overview = &stage.shell.overview;
    let (size, front) = (overview.row.thumb, overview.row.front_thumb);
    assert!(size.0 > 100 && size.1 > 50, "{size:?}");
    for tab in stage.shell.tabs.iter() {
        assert!(overview.thumbs.fits(tab.id, size), "desktop {}", tab.id);
    }
    assert_eq!(images(&stage, front).len(), 1, "the front one, large");
    assert_eq!(images(&stage, size).len(), 2, "a quad a desktop behind");
}

#[test]
fn the_desktop_in_front_is_drawn_larger_than_the_others() {
    let stage = second_in_front();
    let (front, row) = (stage.slot(1), &stage.shell.overview.row);
    for other in [stage.slot(0), stage.slot(2)] {
        assert!(front.width > other.width && front.height > other.height);
        assert_eq!(size_of(other), row.thumb);
    }
    assert_eq!(size_of(front), row.front_thumb);
    let drawn = images(&stage, row.front_thumb);
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    assert_eq!((drawn[0].x, drawn[0].y), (front.x as i32, front.y as i32));
}

#[test]
fn nothing_is_drawn_round_the_desktop_in_front() {
    let mut stage = second_in_front();
    let back = rgba(super::super::compose::backdrop(stage.shell.palette));
    let near = |drawn: [u8; 3]| drawn.iter().zip(back).all(|(a, b)| a.abs_diff(b) <= 2);
    for index in 0..3 {
        let slot = stage.slot(index);
        let (right, bottom) = (slot.x + slot.width, slot.y + slot.height);
        for off in 1..=6 {
            let off = off as f32;
            let mut x = slot.x + 10.0;
            while x < right - 10.0 {
                let above = pixel(&mut stage, (x, slot.y - off));
                assert!(
                    near(above),
                    "slot {index}, {off} px above at {x}: {above:?}"
                );
                x += 9.0;
            }
            let mut y = slot.y + 10.0;
            while y < bottom - 10.0 {
                for at in [slot.x - off, right + off - 1.0] {
                    let side = pixel(&mut stage, (at, y));
                    assert!(near(side), "slot {index}, beside at ({at}, {y}): {side:?}");
                }
                y += 9.0;
            }
        }
    }
}

#[test]
fn mid_glide_the_two_desktops_it_is_between_are_scaled_thumbnails() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.press_key(NamedKey::ArrowRight);
    stage.frames_for(Duration::from_millis(48));
    let overview = &stage.shell.overview;
    let (small, big) = (overview.row.thumb, overview.row.front_thumb);
    let (first, second) = (stage.slot(0), stage.slot(1));
    assert!(first.width > small.0 as f32 && first.width < big.0 as f32);
    assert!(second.width > small.0 as f32 && second.width < big.0 as f32);
    let zooms = overview.scene.zooms.map(|zoom| zoom.expect("two scaled"));
    let to: Vec<_> = zooms.iter().map(|zoom| size_of(zoom.to.rect())).collect();
    assert_eq!(to, [size_of(first), size_of(second)], "each into its slot");
    let from: Vec<_> = zooms.iter().map(|zoom| size_of(zoom.from.rect())).collect();
    assert_eq!(from, [small, big], "the one leaving from its small picture");
    assert_eq!(images(&stage, small).len() + images(&stage, big).len(), 3);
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
fn opening_asks_for_frames_until_the_desktops_are_in_their_slots() {
    let mut stage = three_desktops();
    stage.click(Hit::Overview, MouseButton::Left);
    let area = stage.shell.overview_area();
    stage.frames_for(Duration::from_millis(16));
    let early = stage.shell.overview.openness(stage.now);
    assert!(early > 0.0 && early < 1.0, "{early}");
    assert!(stage.shell.dirty(), "frames while it moves");
    stage.frames_for(SETTLE);
    let slot = stage.slot(0);
    assert!(slot.width < area.width * 0.4);
}
