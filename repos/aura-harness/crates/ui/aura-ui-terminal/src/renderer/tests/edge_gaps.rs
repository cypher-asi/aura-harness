//! The space above the panels matches the space below them. On its own
//! the header row is above and the footer row below, and the borders run
//! through the middle of the rows next to those. A front end drawing the
//! chrome gives the header no row, and places the grid knowing that the
//! panels end [`crate::ROWS_UNDER_PANELS`] rows above its bottom.

use super::*;

const SIZES: [(u16, u16); 3] = [(100, 24), (120, 30), (160, 45)];

/// The first row holding a panel's top corner and the last one holding
/// a bottom corner.
fn border_rows(rows: &[String]) -> (usize, usize) {
    let has = |corners: &[char], row: &String| row.chars().any(|c| corners.contains(&c));
    let top = rows.iter().position(|row| has(&['╭', '┌'], row));
    let bottom = rows.iter().rposition(|row| has(&['╰', '└'], row));
    let screen = rows.join("\n");
    (
        top.unwrap_or_else(|| panic!("no top border: {screen}")),
        bottom.unwrap_or_else(|| panic!("no bottom border: {screen}")),
    )
}

#[test]
fn the_panels_have_as_many_rows_above_them_as_below() {
    for (width, height) in SIZES {
        let rows = render_rows_sized(&mut crate::App::new(), width, height);
        let (top, bottom) = border_rows(&rows);
        let below = rows.len() - 1 - bottom;
        assert!(
            top >= 1,
            "{width}x{height}: the header row is above the panels"
        );
        assert_eq!(
            top, below,
            "{width}x{height}: {top} rows above, {below} below"
        );
    }
}

#[test]
fn hosted_panels_end_the_rows_under_them_short_of_the_bottom() {
    for (width, height) in SIZES {
        let mut app = crate::App::new();
        app.set_host_chrome(true);
        let rows = render_rows_sized(&mut app, width, height);
        let (top, bottom) = border_rows(&rows);
        let below = rows.len() - 1 - bottom;
        assert_eq!(top, 0, "{width}x{height}: the front end draws the header");
        assert_eq!(
            below,
            usize::from(crate::ROWS_UNDER_PANELS),
            "{width}x{height}: {below} rows under the panels"
        );
    }
}
