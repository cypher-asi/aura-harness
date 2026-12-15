//! The heading over a day of a list grouped by day (a channel's QUEUE,
//! HISTORY and MEMBERS' archived members, TASKS, and the agents panel's
//! ARCHIVE): the one list heading ([`ListHeading`]), foldable, reading
//! the day as the Archive and TASKS name it. It is one row, however tall
//! the items under it are, and the day's first item follows it directly,
//! as no blank row follows a section anywhere.
//!
//! ```text
//!  ▾  TODAY
//!  ●  Make the footer links open in a new tab
//!     20:31 · to members
//!  ▸  YESTERDAY
//! ```

use crate::app::days::day_name;
use crate::components::ListHeading;
use chrono::{Local, NaiveDate};

/// The heading of `day`, folded unless `open`, lit while `hovered`.
pub(crate) fn day_heading(day: Option<NaiveDate>, open: bool, hovered: bool) -> ListHeading {
    ListHeading::foldable(day_name(day, Local::now().date_naive()), open).with_hover(hovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::HeadingGap;
    use crate::design::HEADING_ROWS;

    #[test]
    fn a_day_heading_folds_and_takes_one_row() {
        let today = Local::now().date_naive();
        let heading = day_heading(Some(today), true, false);
        assert_eq!(heading.label, "Today");
        assert_eq!(heading.fold, Some(true));
        assert_eq!(heading.gap, HeadingGap::None);
        assert_eq!(heading.height(), HEADING_ROWS);
        let later = day_heading(today.pred_opt(), false, true);
        assert_eq!(later.label, "Yesterday");
        assert_eq!(later.fold, Some(false));
        assert!(later.hovered);
        assert_eq!(later.height(), HEADING_ROWS);
    }
}
