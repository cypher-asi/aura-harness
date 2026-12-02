//! The heading over a day of a channel side panel's list (QUEUE, HISTORY,
//! MEMBERS' archived members): the one list heading
//! ([`ListHeading`]), foldable, reading the day as the Archive and TASKS
//! name it. It takes two rows as MEMBERS' headings do: the list's first
//! has its blank row below it, as ACTIVE does, and every later one above
//! it, as ARCHIVED does.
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
