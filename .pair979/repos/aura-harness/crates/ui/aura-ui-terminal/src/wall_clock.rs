//! Fixture times given as the reader's clock shows them.
//!
//! The panels draw times in the local time zone, so a fixture fixed in
//! UTC (`1_700_000_000_000`, `"2024-11-27T20:44:00Z"`) reads `22:13` on
//! one machine and `14:13` on another, and a golden recorded on one
//! fails on the other. A fixture made here is the same wall-clock time
//! in every time zone, so what the panels draw from it is too, while
//! they still convert it to local time as they do for real data.

use chrono::{DateTime, Local, TimeZone};

/// `y-mo-d h:mi:s` in the local time zone.
///
/// Fixtures pick times well away from the hours clocks change at, so the
/// time exists, and once, everywhere.
fn local(y: i32, mo: u32, d: u32, (h, mi, s): (u32, u32, u32)) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(y, mo, d, h, mi, s)
        .earliest()
        .unwrap_or_else(|| panic!("{y}-{mo}-{d} {h}:{mi}:{s} is no local time here"))
}

/// The ms since the epoch at local time `y-mo-d h:mi:s`.
pub(crate) fn local_ms(y: i32, mo: u32, d: u32, hms: (u32, u32, u32)) -> u64 {
    u64::try_from(local(y, mo, d, hms).timestamp_millis()).expect("a time after the epoch")
}

/// Local time `y-mo-d h:mi:s` as RFC 3339, with the local offset.
pub(crate) fn local_rfc3339(y: i32, mo: u32, d: u32, hms: (u32, u32, u32)) -> String {
    local(y, mo, d, hms).to_rfc3339()
}

#[test]
fn a_local_fixture_reads_as_given_in_local_time() {
    let ms = local_ms(2023, 11, 14, (22, 13, 20));
    let at = DateTime::from_timestamp_millis(i64::try_from(ms).unwrap())
        .unwrap()
        .with_timezone(&Local);
    assert_eq!(
        at.format("%Y-%m-%d %H:%M:%S").to_string(),
        "2023-11-14 22:13:20"
    );
    let parsed = DateTime::parse_from_rfc3339(&local_rfc3339(2024, 11, 27, (20, 44, 0))).unwrap();
    assert_eq!(
        parsed
            .with_timezone(&Local)
            .format("%m-%d %H:%M")
            .to_string(),
        "11-27 20:44"
    );
}
