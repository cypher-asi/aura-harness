use super::*;
use crate::chat::tests::{exchange_with_content, hosted, paint};
use crate::chat::ChatPainter;
use crate::grid::Metrics;
use chrono::TimeZone;

/// 14:05 on Dec 4 2026, an hour east of UTC.
fn now() -> DateTime<FixedOffset> {
    let zone = FixedOffset::east_opt(3600).unwrap();
    zone.with_ymd_and_hms(2026, 12, 4, 14, 5, 0).unwrap()
}

fn ms(at: DateTime<FixedOffset>) -> u64 {
    u64::try_from(at.timestamp_millis()).unwrap()
}

#[test]
fn a_time_reads_as_a_clock_today_and_with_its_date_before() {
    let zone = now().timezone();
    let cases = [
        (zone.with_ymd_and_hms(2026, 12, 4, 12, 58, 0), "12:58 PM"),
        (zone.with_ymd_and_hms(2026, 12, 4, 0, 7, 0), "12:07 AM"),
        (
            zone.with_ymd_and_hms(2026, 11, 26, 9, 30, 0),
            "Nov 26, 9:30 AM",
        ),
        (
            zone.with_ymd_and_hms(2023, 11, 26, 21, 15, 0),
            "Nov 26 2023, 9:15 PM",
        ),
    ];
    for (at, want) in cases {
        assert_eq!(time_label(ms(at.unwrap()), &now()).as_deref(), Some(want));
    }
}

#[test]
fn a_time_is_read_in_the_zone_of_now() {
    // 23:30 UTC on Dec 3 is 00:30 on Dec 4 an hour east: today.
    let utc = chrono::Utc
        .with_ymd_and_hms(2026, 12, 3, 23, 30, 0)
        .unwrap();
    let at = u64::try_from(utc.timestamp_millis()).unwrap();
    assert_eq!(time_label(at, &now()).as_deref(), Some("12:30 AM"));
}

#[test]
fn an_avatar_carries_the_senders_first_letter_upper_cased() {
    assert_eq!(initial("re36").as_deref(), Some("R"));
    assert_eq!(initial("@ CO1").as_deref(), Some("C"));
    assert_eq!(initial("You").as_deref(), Some("Y"));
    assert_eq!(initial("\u{21a9} !"), None);
}

#[test]
fn a_senders_colour_stays_the_same_and_their_replies_share_it() {
    assert_eq!(avatar_color("RE36"), avatar_color("RE36"));
    assert_eq!(avatar_color("RE36 \u{21a9}"), avatar_color("RE36"));
    let colors: std::collections::HashSet<[u8; 4]> = ["RE36", "CO1", "RU384", "QA2", "DE9"]
        .into_iter()
        .map(avatar_color)
        .collect();
    assert!(colors.len() > 1, "senders get different colours");
}

#[test]
fn the_users_avatar_sits_in_the_gutter_beside_its_name() {
    let mut app = exchange_with_content();
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    let (out, _) = paint(&app, &mut painter);
    let view = app.chat_view().unwrap();
    let cell = Metrics::new(14.0).cell.width;
    let spots = painter.painted_spots();
    assert_eq!(view.gutter, aura_ui_terminal::view::chat::AVATAR_GUTTER);
    // The user's avatar, the first rounded quad, sits in the gutter left
    // of the column, top-aligned with the name, 36 pixels at 14pt.
    let avatar = out.under.iter().find(|quad| quad.radius > 0).unwrap();
    let column = f32::from(view.text.x) * cell;
    let gutter = f32::from(view.gutter) * cell;
    let left = f32::from(i16::try_from(avatar.x).unwrap());
    assert!((left - (column - gutter)).abs() < 1.0, "{left}");
    assert_eq!((avatar.w, avatar.h), (36, 36));
    let name = spots[0].1.first().expect("the name's spot");
    assert!(
        (name.rect[0] - column).abs() < 1.0,
        "the name starts the column"
    );
    assert!(
        name.rect[1].abs() < f32::EPSILON,
        "the name heads its block"
    );
}
