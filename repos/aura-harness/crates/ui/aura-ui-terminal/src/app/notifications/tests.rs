use super::*;

fn warning(text: &str) -> Notice {
    (text.to_string(), NotificationType::Warning)
}

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// The notice the band holds, `rows` tall, as a frame drew it.
fn held(text: &str, rows: u16) -> Notifications {
    let mut notices = Notifications::default();
    notices.show(Some(warning(text)));
    notices.settle();
    notices.band(rows);
    notices
}

#[test]
fn a_key_pressed_while_the_words_fade_out_lets_the_fade_go_on() {
    let mut notices = held("one", 3);
    notices.show(None);
    notices.rewind(ms(100));
    let fading = notices.fade().0;
    assert!(fading < 500, "partway out: {fading}");
    notices.show(None);
    assert!(
        notices.fade().0 <= fading,
        "the fade carries on rather than starting over"
    );
}

#[test]
fn a_notice_dismissed_as_it_fades_in_fades_out_from_where_it_was() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    notices.band(0);
    assert!(
        notices.words_shown(),
        "no room to open: straight to the words"
    );
    notices.rewind(ms(40));
    let shown = notices.fade().0;
    notices.show(None);
    let after = notices.fade().0;
    assert!(shown > 100 && shown < 500, "partway in: {shown}");
    assert!(
        after.abs_diff(shown) <= 30,
        "out from {shown}, not from fully shown: {after}"
    );
}

#[test]
fn the_border_turns_back_from_where_it_is() {
    let mut notices = Notifications::default();
    notices.show(Some(warning("one")));
    notices.rewind(ms(100));
    assert_eq!(notices.band(6), 3, "halfway up");
    notices.show(None);
    assert_eq!(notices.current(), None);
    assert_eq!(notices.band(6), 3, "it starts down from there");
    notices.rewind(MOVE);
    notices.stage();
    assert_eq!(notices.band(6), 0);
    assert!(!notices.busy());
}

#[test]
fn a_notice_posted_as_the_border_goes_down_raises_it_from_there() {
    let mut notices = held("one", 6);
    notices.show(None);
    notices.rewind(FADE);
    notices.stage();
    notices.rewind(ms(100));
    assert_eq!(notices.band(6), 3, "halfway down");
    notices.show(Some(warning("two")));
    assert_eq!(
        notices.current().map(|(text, _)| text.as_str()),
        Some("two")
    );
    assert_eq!(notices.band(4), 3, "back up from where it was");
    assert!(!notices.words_shown());
}

#[test]
fn a_notice_with_a_newer_one_waiting_goes_after_a_glance() {
    let mut notices = held("one", 3);
    let glance = notices.since.map(|since| since + NOTIFICATION_GLANCE);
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
    let mut notices = held("one", 3);
    notices.show(Some(warning("two")));
    notices.shown.as_mut().unwrap().1 = Instant::now() - ms(1);
    notices.stage();
    assert_eq!(
        notices.current().map(|(text, _)| text.as_str()),
        Some("two")
    );
    assert_eq!(notices.band(3), 3, "the first fades out in its box");
    notices.rewind(FADE);
    notices.stage();
    assert_eq!(notices.band(3), 3, "the border stays");
    assert!(notices.words_shown(), "and the next fades straight in");
}

#[test]
fn the_border_moves_between_notices_of_different_heights() {
    let mut notices = held("one", 3);
    notices.show(Some(warning("two")));
    notices.shown.as_mut().unwrap().1 = Instant::now() - ms(1);
    notices.stage();
    notices.rewind(FADE);
    notices.stage();
    assert_eq!(notices.band(5), 3, "it leaves from the first one's height");
    assert!(!notices.words_shown());
    notices.rewind(MOVE);
    notices.stage();
    assert_eq!(notices.band(5), 5);
    assert!(notices.words_shown());
}
