//! The days lists group their rows under (the Archive, TASKS, and a
//! channel's QUEUE, HISTORY and archived members): the local day a time
//! falls on, the header naming it, and a list split into its days, which
//! fold to their heading.

use crate::design::HEADING_ROWS;
use chrono::{DateTime, Local, NaiveDate};

/// The local day `ms` (Unix milliseconds) falls on; `None` when the time
/// is unknown.
pub(crate) fn day_of(ms: Option<u64>) -> Option<NaiveDate> {
    let at = ms
        .and_then(|ms| i64::try_from(ms).ok())
        .and_then(DateTime::from_timestamp_millis)?;
    Some(at.with_timezone(&Local).date_naive())
}

/// The local day an RFC 3339 time falls on; `None` when it is empty or
/// does not parse.
pub(crate) fn rfc3339_day(at: &str) -> Option<NaiveDate> {
    let at = DateTime::parse_from_rfc3339(at.trim()).ok()?;
    Some(at.with_timezone(&Local).date_naive())
}

/// Header of `day` as seen on `today`: `Today`, `Yesterday`, else the
/// date in full, as `Wednesday, September 16 2026`. An unknown day reads
/// `Earlier`.
pub(crate) fn day_name(day: Option<NaiveDate>, today: NaiveDate) -> String {
    let Some(day) = day else {
        return "Earlier".to_string();
    };
    if day == today {
        "Today".to_string()
    } else if today.pred_opt() == Some(day) {
        "Yesterday".to_string()
    } else {
        day.format("%A, %B %-d %Y").to_string()
    }
}

/// A row of a list grouped by day: the heading of a day, or an item by
/// its index in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DayRow {
    /// The heading over the items of a day; `None` for an unknown day
    Day(Option<NaiveDate>),
    /// The item at this index of the list
    Item(usize),
}

/// A list whose items fall on `days`, in its order, as rows: a heading
/// wherever the day changes from the item before, then each item. The
/// items of a day that is not `open` are left out; its heading stays.
pub(crate) fn day_rows(
    days: &[Option<NaiveDate>],
    open: impl Fn(Option<NaiveDate>) -> bool,
) -> Vec<DayRow> {
    let mut rows = Vec::with_capacity(days.len() + 1);
    let mut last: Option<Option<NaiveDate>> = None;
    let mut shown = true;
    for (index, &day) in days.iter().enumerate() {
        if last != Some(day) {
            last = Some(day);
            shown = open(day);
            rows.push(DayRow::Day(day));
        }
        if shown {
            rows.push(DayRow::Item(index));
        }
    }
    rows
}

/// The row standing for item `item` in the rows [`day_rows`] makes of
/// `days` and `open`: its own, else the heading of the folded day it is
/// in. `None` past the items.
pub(crate) fn row_of_item(
    days: &[Option<NaiveDate>],
    open: impl Fn(Option<NaiveDate>) -> bool,
    item: usize,
) -> Option<usize> {
    let (mut row, mut heading) = (0, 0);
    let mut last: Option<Option<NaiveDate>> = None;
    let mut shown = true;
    for (index, &day) in days.iter().enumerate() {
        if last != Some(day) {
            last = Some(day);
            shown = open(day);
            heading = row;
            row += 1;
        }
        if index == item {
            return Some(if shown { row } else { heading });
        }
        if shown {
            row += 1;
        }
    }
    None
}

/// Screen rows `row` takes in a list whose items take `item_rows` each:
/// a day's heading is one ([`HEADING_ROWS`]), with no blank row after
/// it or after the day's last item.
pub(crate) const fn day_row_lines(row: DayRow, item_rows: usize) -> usize {
    match row {
        DayRow::Day(_) => HEADING_ROWS,
        DayRow::Item(_) => item_rows,
    }
}

/// Screen rows above row `index` of `rows`, items `item_rows` tall.
pub(crate) fn line_of(rows: &[DayRow], item_rows: usize, index: usize) -> usize {
    let lines = |row| day_row_lines(row, item_rows);
    rows.iter().take(index).copied().map(lines).sum()
}

/// The row of `rows`, items `item_rows` tall, that is `line` screen rows
/// below the top of row `from`; `None` past the last.
pub(crate) fn row_at_line(
    rows: &[DayRow],
    item_rows: usize,
    (from, line): (usize, usize),
) -> Option<usize> {
    let mut at = 0;
    for (index, &row) in rows.iter().enumerate().skip(from) {
        at += day_row_lines(row, item_rows);
        if line < at {
            return Some(index);
        }
    }
    None
}

/// How many rows of `rows`, items `item_rows` tall, from `from` fit whole
/// in `lines` screen rows: at least one.
pub(crate) fn rows_that_fit(
    rows: &[DayRow],
    item_rows: usize,
    (from, lines): (usize, usize),
) -> usize {
    let mut used = 0;
    let mut fit = 0;
    for &row in rows.iter().skip(from) {
        used += day_row_lines(row, item_rows);
        if used > lines {
            break;
        }
        fit += 1;
    }
    fit.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(2026, 9, d)
    }

    #[test]
    fn a_heading_starts_each_day_and_a_folded_day_keeps_only_it() {
        let days = [date(16), date(16), date(15), None];
        let all = day_rows(&days, |_| true);
        assert_eq!(
            all,
            vec![
                DayRow::Day(date(16)),
                DayRow::Item(0),
                DayRow::Item(1),
                DayRow::Day(date(15)),
                DayRow::Item(2),
                DayRow::Day(None),
                DayRow::Item(3),
            ]
        );
        let open = |day| day != date(16);
        let folded = day_rows(&days, open);
        assert_eq!(folded[..2], [DayRow::Day(date(16)), DayRow::Day(date(15))]);
        assert_eq!(row_of_item(&days, open, 1), Some(0), "under its heading");
        assert_eq!(row_of_item(&days, open, 2), Some(2));
        assert_eq!(row_of_item(&days, open, 3), Some(4));
        assert_eq!(row_of_item(&days, |_| true, 1), Some(2));
        assert_eq!(row_of_item(&days, open, 4), None);
        assert!(day_rows(&[], |_| true).is_empty());
    }

    #[test]
    fn days_read_today_yesterday_then_the_date() {
        let today = date(16).unwrap_or_default();
        assert_eq!(day_name(date(16), today), "Today");
        assert_eq!(day_name(date(15), today), "Yesterday");
        assert_eq!(day_name(date(14), today), "Monday, September 14 2026");
        assert_eq!(day_name(None, today), "Earlier");
    }

    #[test]
    fn an_rfc3339_time_falls_on_its_local_day() {
        let at = "2026-09-16T12:00:00Z";
        let local = DateTime::parse_from_rfc3339(at).map(|t| t.with_timezone(&Local));
        assert_eq!(rfc3339_day(at), local.ok().map(|t| t.date_naive()));
        assert_eq!(rfc3339_day(""), None);
        assert_eq!(rfc3339_day("soon"), None);
    }

    #[test]
    fn headings_take_one_row_and_items_their_own_height() {
        let rows = [
            DayRow::Day(None),
            DayRow::Item(0),
            DayRow::Item(1),
            DayRow::Day(None),
            DayRow::Item(2),
        ];
        for item in [2, 4] {
            assert_eq!(line_of(&rows, item, 0), 0);
            assert_eq!(line_of(&rows, item, 1), 1, "no blank row under a heading");
            assert_eq!(line_of(&rows, item, 3), 1 + 2 * item, "none after a day");
            assert_eq!(line_of(&rows, item, 5), 2 + 3 * item);
            assert_eq!(row_at_line(&rows, item, (0, 0)), Some(0));
            assert_eq!(row_at_line(&rows, item, (0, 1)), Some(1));
            assert_eq!(row_at_line(&rows, item, (0, item)), Some(1));
            assert_eq!(row_at_line(&rows, item, (1, item)), Some(2));
            assert_eq!(row_at_line(&rows, item, (4, item)), None);
            assert_eq!(rows_that_fit(&rows, item, (0, 1 + item)), 2);
            assert_eq!(rows_that_fit(&rows, item, (1, 1)), 1, "at least one");
        }
    }
}
