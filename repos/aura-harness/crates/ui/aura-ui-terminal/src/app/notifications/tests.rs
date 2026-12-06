//! The band's motion on a clock the tests set: every frame is drawn at a
//! time given here, so no result depends on how fast the test runs.

use super::*;

fn warning(text: &str) -> Notice {
    (text.to_string(), NotificationType::Warning)
}

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Whether the band is open `rows`, give or take the float math.
fn near(lift: f32, rows: f32) -> bool {
    (lift - rows).abs() < 0.01
}

/// The notice the band holds, `rows` tall, as a frame drew it, and when
/// it was held.
fn held(text: &str, rows: u16) -> (Notifications, Instant) {
    let mut notices = Notifications::default();
    notices.show(Some(warning(text)));
    notices.settle();
    let since = notices.since.expect("held");
    notices.band(rows, since);
    (notices, since)
}

#[test]
fn the_border_eases_out_and_the_box_waits_for_it() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    let t0 = Instant::now();
    assert!(near(notices.band(4, t0), 0.0), "the first frame starts it");
    let lift = notices.band(4, t0 + ms(50));
    assert!(
        lift > 2.0 && lift < 3.0,
        "a quarter of the time, more than half the way: {lift}"
    );
    assert!(!notices.box_shown(), "no box while the border moves");
    assert_eq!(notices.fade(t0 + ms(50)).0, 0);

    // The fade starts where the move ended, 50 ms ago.
    let later = t0 + MOVE + ms(50);
    notices.stage(later);
    assert!(near(notices.band(4, later), 4.0));
    assert!(notices.box_shown());
    let shown = notices.fade(later).0;
    assert!(
        shown > 600 && shown < 800,
        "a third of the fade, most of the way in: {shown}"
    );
}

#[test]
fn a_notice_waits_for_its_first_frame_however_late_it_comes() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    let late = Instant::now() + Duration::from_secs(5);
    notices.stage(late);
    assert!(near(notices.band(4, late), 0.0), "it starts on this frame");
    assert!(near(notices.band(4, late + MOVE), 4.0));
}

#[test]
fn a_notice_held_is_due_to_go_when_its_time_is_up() {
    let (mut notices, _) = held("one", 3);
    let until = notices.shown.as_ref().map(|(_, until)| *until);
    assert!(until.is_some());
    assert_eq!(notices.due(), until);
    assert!(!notices.animating(), "held still, it draws no frames");

    notices.show(None);
    assert_eq!(notices.due(), None, "fading out, it has gone");
    assert!(notices.animating());
}

#[test]
fn a_key_pressed_while_the_box_fades_out_lets_the_fade_go_on() {
    let (mut notices, since) = held("one", 3);
    notices.show_at(None, since);
    let fading = notices.fade(since + ms(100)).0;
    assert!(fading < 500, "partway out: {fading}");
    notices.show_at(None, since + ms(100));
    assert!(
        notices.fade(since + ms(100)).0 <= fading,
        "the fade carries on rather than starting over"
    );
}

#[test]
fn a_notice_dismissed_as_it_fades_in_fades_out_from_where_it_was() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    let t0 = Instant::now();
    notices.band(0, t0);
    assert!(notices.box_shown(), "no room to open: straight to the box");
    let at = t0 + ms(20);
    let shown = notices.fade(at).0;
    notices.show_at(None, at);
    let after = notices.fade(at).0;
    assert!(shown > 100 && shown < 500, "partway in: {shown}");
    assert_eq!(after, shown, "out from {shown}, not from fully shown");
}

#[test]
fn the_border_turns_back_from_where_it_is() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    let t0 = Instant::now();
    notices.band(6, t0);
    let up = notices.band(6, t0 + ms(100));
    assert!(near(up, 5.25), "half the time, most of the way up: {up}");
    notices.show_at(None, t0 + ms(100));
    assert_eq!(notices.current(), None);
    let back = notices.band(6, t0 + ms(100));
    assert!(near(back, up), "it starts down from there: {back}");
    let down = t0 + ms(100) + MOVE;
    notices.stage(down);
    assert!(near(notices.band(6, down), 0.0));
    assert!(!notices.busy());
}

#[test]
fn a_notice_posted_as_the_border_goes_down_raises_it_from_there() {
    let (mut notices, since) = held("one", 6);
    notices.show_at(None, since);
    notices.stage(since + FADE);
    let at = since + FADE + ms(100);
    let down = notices.band(6, at);
    assert!(near(down, 0.75), "most of the way down: {down}");
    notices.show(Some(warning("two")));
    assert_eq!(
        notices.current().map(|(text, _)| text.as_str()),
        Some("two")
    );
    let back = notices.band(4, at);
    assert!(near(back, down), "back up from where it was: {back}");
    assert!(!notices.box_shown());
}

#[test]
fn a_notice_with_a_newer_one_waiting_goes_after_a_glance() {
    let (mut notices, since) = held("one", 3);
    let glance = Some(since + NOTIFICATION_GLANCE);
    notices.show(Some(warning("two")));
    let text = |notice: Option<&Notice>| notice.map(|(text, _)| text.clone());
    assert_eq!(
        text(notices.current()),
        Some("two".into()),
        "the app says the newest"
    );
    assert_eq!(
        text(notices.visible()),
        Some("one".into()),
        "while the box holds the first"
    );
    assert_eq!(notices.shown.as_ref().map(|(_, until)| *until), glance);
    notices.hold_for(Duration::from_secs(30));
    assert_eq!(
        notices.shown.as_ref().map(|(_, until)| *until),
        glance,
        "a long read waits for no one"
    );
}

#[test]
fn the_next_notice_of_the_same_height_fades_in_where_the_border_is() {
    let (mut notices, since) = held("one", 3);
    notices.show(Some(warning("two")));
    let gone = since + NOTIFICATION_GLANCE;
    notices.stage(gone);
    assert_eq!(
        notices.current().map(|(text, _)| text.as_str()),
        Some("two")
    );
    assert!(
        near(notices.band(3, gone), 3.0),
        "the first fades out in its box"
    );
    notices.stage(gone + FADE);
    assert!(near(notices.band(3, gone + FADE), 3.0), "the border stays");
    assert!(notices.box_shown(), "and the next fades straight in");
}

#[test]
fn the_border_moves_between_notices_of_different_heights() {
    let (mut notices, since) = held("one", 3);
    notices.show(Some(warning("two")));
    let gone = since + NOTIFICATION_GLANCE + FADE;
    notices.stage(gone);
    assert!(
        near(notices.band(5, gone), 3.0),
        "it leaves from the first one's height"
    );
    assert!(!notices.box_shown());
    notices.stage(gone + MOVE);
    assert!(near(notices.band(5, gone + MOVE), 5.0));
    assert!(notices.box_shown());
}
