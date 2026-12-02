//! The heading over a day of a list grouped by day (a channel's QUEUE,
//! HISTORY and MEMBERS' archived members, and the agents panel's
//! ARCHIVE): the one list heading
//! ([`ListHeading`]), foldable, reading the day as the Archive and TASKS
//! name it. On QUEUE and HISTORY it takes two rows, as their items take
//! two or more: the list's first has its blank row below it, every later
//! one above it. Under MEMBERS' ARCHIVED and on ARCHIVE it is one row, as
//! those lists' rows are.
//!
//! ```text
//!  ▾  TODAY
//!
//!  …
//!
//!  ▸  YESTERDAY
//! ```

use crate::app::days::day_name;
use crate::components::{HeadingGap, ListHeading};
use chrono::{Local, NaiveDate};

/// The heading of `day`, folded unless `open`, lit while `hovered`;
/// `first` when it is the list's first row.
pub(crate) fn day_heading(
    day: Option<NaiveDate>,
    open: bool,
    first: bool,
    hovered: bool,
) -> ListHeading {
    let gap = if first {
        HeadingGap::Below
    } else {
        HeadingGap::Above
    };
    ListHeading::foldable(day_name(day, Local::now().date_naive()), open)
        .with_gap(gap)
        .with_hover(hovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::days::DAY_HEADING_ROWS;

    #[test]
    fn a_day_heading_folds_and_takes_two_rows() {
        let today = Local::now().date_naive();
        let heading = day_heading(Some(today), true, true, false);
        assert_eq!(heading.label, "Today");
        assert_eq!(heading.fold, Some(true));
        assert_eq!(heading.gap, HeadingGap::Below);
        assert_eq!(heading.height(), DAY_HEADING_ROWS);
        let later = day_heading(today.pred_opt(), false, false, true);
        assert_eq!(later.label, "Yesterday");
        assert_eq!(later.fold, Some(false));
        assert_eq!(later.gap, HeadingGap::Above);
        assert!(later.hovered);
        assert_eq!(later.height(), DAY_HEADING_ROWS);
    }
}
