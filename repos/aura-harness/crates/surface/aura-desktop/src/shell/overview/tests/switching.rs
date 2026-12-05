//! Switching desktops in the overview: a click, keys, the wheel, a
//! touchpad swipe and a drag.

use super::*;
use winit::dpi::PhysicalPosition;
use winit::event::MouseScrollDelta;

#[test]
fn a_click_on_a_thumbnail_switches_to_it_and_closes() {
    let mut stage = three_desktops();
    stage.open_overview();
    let at = middle(stage.slot(2));
    assert_eq!(stage.shell.overview.row.hit(at), Some(Spot::Desktop(2)));
    stage.click_at(at);
    assert_eq!(stage.front(), 2);
    assert!(!stage.shell.overview.is_open());
    assert_eq!(stage.asked(), [r#"FocusAgent("a3")"#]);
}

#[test]
fn a_click_on_the_backdrop_closes_on_the_same_desktop() {
    let mut stage = three_desktops();
    stage.open_overview();
    let below = stage.slot(1);
    stage.click_at(Point::new(40.0, below.y + below.height + 200.0));
    assert!(!stage.shell.overview.is_open());
    assert_eq!(stage.front(), 0);
}

#[test]
fn arrows_home_and_end_switch_and_leave_it_open() {
    let mut stage = three_desktops();
    stage.open_overview();
    let steps = [
        (NamedKey::ArrowRight, 1),
        (NamedKey::ArrowDown, 2),
        (NamedKey::ArrowRight, 2),
        (NamedKey::ArrowLeft, 1),
        (NamedKey::Home, 0),
        (NamedKey::ArrowUp, 0),
        (NamedKey::End, 2),
    ];
    for (key, front) in steps {
        stage.press_key(key);
        assert_eq!(stage.front(), front, "{key:?}");
        assert!(stage.shell.overview.is_open(), "{key:?}");
    }
}

#[test]
fn a_digit_switches_and_closes() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.type_text("9");
    assert!(stage.shell.overview.is_open(), "no ninth desktop");
    stage.type_text("2");
    assert_eq!(stage.front(), 1);
    assert!(!stage.shell.overview.is_open());
}

#[test]
fn the_wheel_steps_a_desktop_a_notch_either_way() {
    let mut stage = three_desktops();
    stage.open_overview();
    let wheel = |stage: &mut Stage, x: f32, y: f32| {
        stage
            .shell
            .wheel(MouseScrollDelta::LineDelta(x, y), stage.now);
        stage.shell.frame(stage.now);
        stage.front()
    };
    assert_eq!(wheel(&mut stage, 0.0, -1.0), 1, "down: the next");
    assert_eq!(wheel(&mut stage, -1.0, 0.2), 2, "sideways counts more");
    assert_eq!(wheel(&mut stage, 0.0, -1.0), 2, "no wrap at the end");
    assert_eq!(wheel(&mut stage, 0.0, 1.0), 1, "up: the one before");
    assert!(stage.shell.overview.is_open());
}

#[test]
fn a_swipe_steps_one_desktop_however_far_it_carries_on() {
    let mut stage = three_desktops();
    stage.open_overview();
    let swipe = |stage: &mut Stage, x: f64| {
        for _ in 0..12 {
            let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(x, 0.0));
            stage.shell.wheel(delta, stage.now);
            stage.now += Duration::from_millis(8);
        }
        stage.shell.frame(stage.now);
    };
    swipe(&mut stage, -40.0);
    assert_eq!(stage.front(), 1, "one swipe, one desktop");
    stage.now += Duration::from_millis(400);
    swipe(&mut stage, -40.0);
    assert_eq!(stage.front(), 2);
    stage.now += Duration::from_millis(400);
    swipe(&mut stage, 40.0);
    assert_eq!(stage.front(), 1, "back the other way");
}

#[test]
fn dragging_the_row_switches_without_a_click() {
    let mut stage = three_desktops();
    stage.open_overview();
    let pitch = stage.shell.overview.row.pitch;
    let from = middle(stage.slot(0));
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    for step in 1..=10 {
        let x = from.x - pitch * 1.2 * step as f32 / 10.0;
        stage.shell.pointer_moved(Point::new(x, from.y));
    }
    assert_eq!(stage.front(), 1, "pulled left a slot: the next");
    assert_eq!(
        stage.shell.cursor_icon(),
        winit::window::CursorIcon::Grabbing
    );
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    assert!(stage.shell.overview.is_open(), "a drag is no click");
    assert_eq!(stage.front(), 1);
}

#[test]
fn the_desktop_brought_forward_elsewhere_is_followed() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.click(Hit::Tab(2), MouseButton::Left);
    stage.frames_for(Duration::from_millis(300));
    let overview = &stage.shell.overview;
    assert!(overview.is_open());
    assert!((overview.glide.target() - 2.0).abs() < f32::EPSILON);
    assert!((overview.glide_at(stage.now) - 2.0).abs() < f32::EPSILON);
}
