//! The shared behaviors: interaction, drag, scroll, anchoring and focus.

use std::time::Instant;
use zui::behavior::{
    place, Activated, Align, Axis, Drag, DragEvent, Focus, Interaction, Placement, Scroll, Side,
};
use zui::event::{Event, Key as KeyPress, KeyCode, Modifiers};
use zui::geom::{Point, Rect, Size};
use zui::{Key, MotionSpec, State};

const BOUNDS: Rect = Rect::new(10.0, 10.0, 20.0, 10.0);
const IN: Point = Point::new(15.0, 15.0);
const OUT: Point = Point::new(50.0, 50.0);

#[test]
fn a_press_and_release_inside_activates() {
    let mut i = Interaction::default();
    i.handle(&Event::PointerMove(IN), BOUNDS);
    assert!(i.states().contains(State::Hover));
    assert_eq!(i.handle(&Event::press(IN), BOUNDS), None);
    assert!(i.states().contains(State::Pressed));
    assert_eq!(
        i.handle(&Event::release(IN), BOUNDS),
        Some(Activated::Pointer)
    );
    assert!(!i.is_pressed());
}

#[test]
fn a_release_outside_or_without_a_press_does_not_activate() {
    let mut i = Interaction::default();
    i.handle(&Event::press(IN), BOUNDS);
    assert_eq!(i.handle(&Event::release(OUT), BOUNDS), None);
    assert_eq!(i.handle(&Event::release(IN), BOUNDS), None);
    i.handle(&Event::PointerMove(IN), BOUNDS);
    i.handle(&Event::PointerLeave, BOUNDS);
    assert!(!i.is_hovered());
}

#[test]
fn keys_activate_only_with_focus_and_disabled_takes_nothing() {
    let mut i = Interaction::default();
    assert_eq!(i.handle(&Event::key(KeyCode::Enter), BOUNDS), None);
    i.handle(&Event::Focus(true), BOUNDS);
    assert_eq!(
        i.handle(&Event::key(KeyCode::Space), BOUNDS),
        Some(Activated::Key)
    );
    assert!(i.states().contains(State::Focused));
    i.set_disabled(true);
    i.handle(&Event::press(IN), BOUNDS);
    assert_eq!(i.handle(&Event::release(IN), BOUNDS), None);
    assert!(i.states().contains(State::Disabled));
    assert!(!i.states().contains(State::Hover));
}

#[test]
fn a_drag_waits_for_its_threshold_and_keeps_to_its_axis() {
    let mut d = Drag::new(4.0, Some(Axis::Horizontal));
    assert_eq!(d.handle(&Event::press(IN), BOUNDS), None);
    assert_eq!(
        d.handle(&Event::PointerMove(Point::new(17.0, 25.0)), BOUNDS),
        None,
        "2 across, under the threshold"
    );
    let moved = d.handle(&Event::PointerMove(Point::new(20.0, 25.0)), BOUNDS);
    assert_eq!(
        moved,
        Some(DragEvent::Moved {
            delta: Point::new(5.0, 0.0),
            total: Point::new(5.0, 0.0)
        })
    );
    assert!(d.is_active());
    let moved = d.handle(&Event::PointerMove(Point::new(22.0, 0.0)), BOUNDS);
    assert_eq!(
        moved,
        Some(DragEvent::Moved {
            delta: Point::new(2.0, 0.0),
            total: Point::new(7.0, 0.0)
        })
    );
    assert_eq!(
        d.handle(&Event::release(Point::new(23.0, 0.0)), BOUNDS),
        Some(DragEvent::Ended {
            total: Point::new(8.0, 0.0)
        })
    );
    assert!(!d.is_active());
}

#[test]
fn a_drag_under_its_threshold_is_a_click_and_outside_is_nothing() {
    let mut d = Drag::new(4.0, None);
    d.handle(&Event::press(IN), BOUNDS);
    assert_eq!(
        d.handle(&Event::release(IN), BOUNDS),
        Some(DragEvent::Clicked)
    );
    assert_eq!(d.handle(&Event::press(OUT), BOUNDS), None);
    assert_eq!(
        d.handle(&Event::PointerMove(Point::new(90.0, 90.0)), BOUNDS),
        None
    );
}

#[test]
fn scrolling_clamps_to_the_content() {
    let now = Instant::now();
    let mut s = Scroll::new(MotionSpec::INSTANT);
    s.set_extent(10.0, 30.0);
    assert!((s.max() - 20.0).abs() < 1e-6);
    s.scroll_by(-5.0, now);
    assert!(s.offset(now).abs() < 1e-6);
    s.scroll_by(50.0, now);
    assert!((s.offset(now) - 20.0).abs() < 1e-6);
    assert!(s.at_end());
    s.set_extent(10.0, 15.0);
    assert!(
        (s.offset(now) - 5.0).abs() < 1e-6,
        "shorter content pulls it back"
    );
}

#[test]
fn scrolling_brings_a_range_into_view_and_places_the_thumb() {
    let now = Instant::now();
    let mut s = Scroll::new(MotionSpec::INSTANT);
    s.set_extent(10.0, 40.0);
    s.into_view(25.0, 2.0, now);
    assert!((s.offset(now) - 17.0).abs() < 1e-6);
    s.into_view(20.0, 2.0, now);
    assert!((s.offset(now) - 17.0).abs() < 1e-6, "already in view");
    s.into_view(3.0, 2.0, now);
    assert!((s.offset(now) - 3.0).abs() < 1e-6);
    let thumb = s.thumb(10.0, 1.0, now).unwrap();
    assert!((thumb.len - 2.5).abs() < 1e-6);
    assert!((thumb.start - 7.5 * 3.0 / 30.0).abs() < 1e-6);
    let wheel = Event::Wheel {
        at: IN,
        delta: Point::new(0.0, 4.0),
    };
    assert!(s.handle(&wheel, BOUNDS, now));
    assert!(!s.handle(
        &Event::Wheel {
            at: OUT,
            delta: Point::new(0.0, 4.0)
        },
        BOUNDS,
        now
    ));
    s.set_extent(10.0, 5.0);
    assert_eq!(s.thumb(10.0, 1.0, now), None);
}

#[test]
fn smooth_scrolling_moves_on_its_motion() {
    let now = Instant::now();
    let mut s = Scroll::new(MotionSpec::STANDARD);
    s.set_extent(10.0, 40.0);
    s.scroll_to(20.0, now);
    assert!(s.running(now + std::time::Duration::from_millis(10)));
    assert!((s.target() - 20.0).abs() < 1e-6);
    assert!(s.offset(now + std::time::Duration::from_millis(10)) < 20.0);
}

const VIEW: Rect = Rect::new(0.0, 0.0, 100.0, 100.0);

#[test]
fn a_popup_goes_where_asked_when_it_fits() {
    let below = Placement {
        side: Side::Bottom,
        align: Align::Start,
        gap: 1.0,
    };
    let placed = place(
        Rect::new(10.0, 10.0, 20.0, 5.0),
        Size::new(30.0, 20.0),
        VIEW,
        below,
    );
    assert_eq!(placed.side, Side::Bottom);
    assert_eq!(placed.rect, Rect::new(10.0, 16.0, 30.0, 20.0));
}

#[test]
fn a_popup_flips_when_it_does_not_fit_and_shifts_to_stay_on_screen() {
    let below = Placement {
        side: Side::Bottom,
        align: Align::Center,
        gap: 0.0,
    };
    let placed = place(
        Rect::new(85.0, 90.0, 10.0, 5.0),
        Size::new(30.0, 20.0),
        VIEW,
        below,
    );
    assert_eq!(placed.side, Side::Top);
    assert_eq!(
        placed.rect,
        Rect::new(70.0, 70.0, 30.0, 20.0),
        "flipped above, shifted left"
    );
    let right = Placement {
        side: Side::Right,
        align: Align::Start,
        gap: 2.0,
    };
    let placed = place(
        Rect::new(80.0, 0.0, 10.0, 10.0),
        Size::new(30.0, 10.0),
        VIEW,
        right,
    );
    assert_eq!(placed.side, Side::Left);
    assert_eq!(placed.rect.x, 48.0);
}

#[test]
fn a_popup_that_fits_nowhere_stays_on_its_side() {
    let below = Placement {
        side: Side::Bottom,
        align: Align::Start,
        gap: 0.0,
    };
    let placed = place(
        Rect::new(0.0, 45.0, 10.0, 10.0),
        Size::new(10.0, 60.0),
        VIEW,
        below,
    );
    assert_eq!(placed.side, Side::Bottom);
    assert_eq!(placed.rect.y, 40.0, "shifted up as far as it fits");
}

#[test]
fn focus_walks_its_order_with_tab_and_wraps() {
    let keys: Vec<Key> = ["a", "b", "c"].into_iter().map(Key::from).collect();
    let mut f = Focus::new(keys);
    assert!(f.handle(&Event::key(KeyCode::Tab)));
    assert_eq!(f.current(), Some(&Key::from("a")));
    let back = Event::Key(KeyPress {
        code: KeyCode::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
    assert!(f.handle(&back));
    assert_eq!(f.current(), Some(&Key::from("c")));
    f.next();
    assert!(f.is_focused(&Key::from("a")));
    assert!(f.set(&Key::from("b")));
    assert!(!f.set(&Key::from("z")));
    assert!(!f.handle(&Event::key(KeyCode::Enter)));
}
