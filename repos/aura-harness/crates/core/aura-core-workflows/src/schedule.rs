//! Compatibility boundary for the cron expressions stored in workflow and process records.

use croner::{parser::CronParser, Cron};
use jiff::{tz::TimeZone, Timestamp};

/// A parsed schedule, bound to the time zone in which its fields are read.
#[derive(Debug, Clone)]
pub struct CronSchedule {
    cron: Cron,
    zone: TimeZone,
}

pub(super) fn schedule_zone(zone: Option<&str>) -> Result<TimeZone, String> {
    match zone.map(str::trim) {
        None | Some("" | "local") => Ok(TimeZone::system()),
        Some(name) if name.eq_ignore_ascii_case("utc") => Ok(TimeZone::UTC),
        Some(name) => name
            .parse::<chrono_tz::Tz>()
            .ok()
            .and_then(|tz| TimeZone::get(tz.name()).ok())
            .ok_or_else(|| {
                format!("unknown time zone {name}; use an IANA name such as Europe/Paris")
            }),
    }
}

impl CronSchedule {
    /// A five-field workflow ignition.
    ///
    /// # Errors
    /// Returns an error for an invalid expression or time zone.
    pub fn workflow(expr: &str, zone: Option<&str>) -> Result<Self, String> {
        if expr.split_whitespace().count() != 5 {
            return Err("a schedule is a five-field cron".into());
        }
        Self::parse(expr, schedule_zone(zone)?)
    }

    /// A process schedule in UTC, optionally including seconds and a year.
    ///
    /// # Errors
    /// Returns an error for an invalid expression.
    pub fn process(expr: &str) -> Result<Self, String> {
        let expr = match expr.trim() {
            "@yearly" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 1",
            "@daily" => "0 0 * * *",
            "@hourly" => "0 * * * *",
            expr => expr,
        };
        Self::parse(expr, TimeZone::UTC)
    }

    fn parse(expr: &str, zone: TimeZone) -> Result<Self, String> {
        let mut fields: Vec<_> = expr.split_whitespace().collect();
        if fields.len() == 5 {
            fields.insert(0, "0");
        }
        if fields.len() == 6 {
            fields.push("*");
        }
        if fields.len() != 7 {
            return Err("expected five, six or seven cron fields".into());
        }
        let mut normalized = Vec::new();
        for (index, field) in fields.into_iter().enumerate() {
            normalized.push(
                normalize_field(index, field)
                    .ok_or_else(|| format!("invalid cron field {}: {field:?}", index + 1))?,
            );
        }
        let mut cron = CronParser::builder()
            .alternative_weekdays(true)
            .dom_and_dow(true)
            .build()
            .parse(&normalized.join(" "))
            .map_err(|e| e.to_string())?;
        // Use croner's interval DST policy even for a single wall time: skip
        // nonexistent times and visit both instants in a fold. This flag
        // controls job classification, not the set of matching seconds.
        cron.pattern.seconds.from_wildcard = true;
        Ok(Self { cron, zone })
    }

    /// First scheduled Unix second strictly after `second`. All fires are on
    /// whole seconds, so callers may floor subsecond timestamps first.
    #[must_use]
    pub fn next_after_second(&self, second: i64) -> Option<i64> {
        // No supported local year starts before 1969-12-30 UTC.
        let at = Timestamp::from_second(second.max(-172_800))
            .ok()?
            .to_zoned_datetime(self.zone.clone());
        if at.year() > 2100 {
            return None;
        }
        self.cron
            .find_next_occurrence(&at, false)
            .ok()
            .map(|z| z.timestamp().as_second())
    }
}

// Translate only the stored dialect. In particular years are 1970..=2100
// (including the origin for */n), and weekdays are Sunday=1 to Saturday=7.
// Passing arbitrary fields through would admit Quartz extensions such as L/#.
fn normalize_field(index: usize, field: &str) -> Option<String> {
    let (min, max) = [
        (0, 59),
        (0, 59),
        (0, 23),
        (1, 31),
        (1, 12),
        (1, 7),
        (1970, 2100),
    ][index];
    let ordinal = |s| field_ordinal(index, min, max, s);
    let mut list = Vec::new();
    for item in field.split(',') {
        let (base, step) = match item.split_once('/') {
            Some((base, n)) if n.bytes().all(|b| b.is_ascii_digit()) => {
                let n = n.parse::<u16>().ok()?;
                if !(1..=max).contains(&n) {
                    return None;
                }
                (base, Some(n))
            }
            Some(_) => return None,
            None => (item, None),
        };
        let (start, end) = if base == "*" || (base == "?" && matches!(index, 3 | 5)) {
            (min, max)
        } else if let Some((lo, hi)) = base.split_once('-') {
            if lo.starts_with(char::is_alphabetic) != hi.starts_with(char::is_alphabetic) {
                return None;
            }
            (ordinal(lo)?, ordinal(hi)?)
        } else {
            if step.is_some() && base.starts_with(char::is_alphabetic) {
                return None;
            }
            let n = ordinal(base)?;
            (n, if step.is_some() { max } else { n })
        };
        if start > end {
            return None;
        }
        list.push(match step {
            Some(step) => format!("{start}-{end}/{step}"),
            None if start == end => start.to_string(),
            None => format!("{start}-{end}"),
        });
    }
    Some(list.join(","))
}

fn field_names(index: usize) -> &'static [&'static str] {
    match index {
        4 => &[
            "january",
            "february",
            "march",
            "april",
            "may",
            "june",
            "july",
            "august",
            "september",
            "october",
            "november",
            "december",
        ],
        5 => &[
            "sunday",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
        ],
        _ => &[],
    }
}

fn field_ordinal(index: usize, min: u16, max: u16, s: &str) -> Option<u16> {
    let n = if s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse().ok()?
    } else if index == 5 && s.eq_ignore_ascii_case("tues") {
        3
    } else if index == 5 && s.eq_ignore_ascii_case("thurs") {
        5
    } else {
        u16::try_from(
            field_names(index)
                .iter()
                .position(|n| s.eq_ignore_ascii_case(n) || s.eq_ignore_ascii_case(&n[..3]))?
                + 1,
        )
        .ok()?
    };
    (min..=max).contains(&n).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_years_and_field_counts() {
        let last = 4_133_980_799; // 2100-12-31T23:59:59Z
        let every_second = CronSchedule::process("* * * * * *").unwrap();
        assert_eq!(every_second.next_after_second(last - 1), Some(last));
        assert_eq!(every_second.next_after_second(last), None);
        assert_eq!(every_second.next_after_second(-2), Some(0));
        let decennial = CronSchedule::process("0 0 0 1 jan * */10").unwrap();
        assert_eq!(decennial.next_after_second(0), Some(315_532_800)); // 1980
        assert_eq!(
            CronSchedule::process("0 0 0 1 1 * 2030")
                .unwrap()
                .next_after_second(1_893_456_000),
            None
        );
        assert_eq!(
            CronSchedule::process("* * * * *")
                .unwrap()
                .next_after_second(0),
            Some(60)
        );
        assert!(CronSchedule::workflow("0 * * * * *", None).is_err());
        for invalid in [
            "0 0 0 * * * 2101",
            "0 0 0 * * * 1969",
            "0 0 * * 0",
            "0 0 L * *",
            "*/0 * * * *",
            "*/60 * * * *",
        ] {
            assert!(CronSchedule::process(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn day_of_month_and_weekday_must_both_match() {
        for expr in ["0 0 13 * 6", "0 0 13 * Friday"] {
            let schedule = CronSchedule::process(expr).unwrap();
            // First Friday the 13th after New Year's Day 2026 is in February.
            assert_eq!(
                schedule.next_after_second(1_767_225_600),
                Some(1_770_940_800)
            );
        }
    }

    #[test]
    fn paris_skips_the_spring_gap_and_fires_twice_in_the_fall_fold() {
        let daily = CronSchedule::workflow("30 2 * * *", Some("Europe/Paris")).unwrap();
        // Saturday March 28 at 02:30 -> Monday March 30 at 02:30.
        assert_eq!(daily.next_after_second(1_774_661_400), Some(1_774_830_600));
        // October 25 at 02:30 CEST, then 02:30 CET.
        assert_eq!(daily.next_after_second(1_792_888_199), Some(1_792_888_200));
        assert_eq!(daily.next_after_second(1_792_888_200), Some(1_792_891_800));
    }
}
