//! A gap under a row both frames have that both frames paint rows in, as
//! a section of a list longer than its panel leaves when it folds: what
//! it held runs to the panel's bottom before the click, and what comes
//! after it runs there now. Both frames' rows are drawn, the section's
//! growing or shrinking and the rest pushed down or rising after it, so
//! neither appears or goes in one frame.

use super::*;

/// Every quad of `buffer` on the rows `from..ROWS`, kept as rows going.
fn going_from(buffer: &Buffer, from: u16) -> Vec<(u16, Quad)> {
    (from..ROWS).flat_map(|row| going(buffer, row)).collect()
}

/// The line on row 0 with three blue rows under it, and the same line
/// with one red row under it: the section open, then folded with what
/// came after it come up.
fn section() -> (Buffer, Buffer) {
    let open = lines(&[
        (0, "line", GREEN),
        (1, "one", BLUE),
        (2, "two", BLUE),
        (3, "three", BLUE),
    ]);
    let folded = lines(&[(0, "line", GREEN), (1, "after", RED)]);
    (open, folded)
}

/// Where row `k` of the 18-pixel rows the tests paint starts.
fn top(k: i32) -> i32 {
    let (_, [line, ..]) = open_rows();
    line.0 + 18 * k
}

#[test]
fn a_section_closing_over_more_rows_than_fit_shrinks_and_what_follows_rises() {
    let (open, folded) = section();
    let gone = going_from(&open, 1);
    let was = [Some(0), None, None, None];
    let at = |at: f32| {
        let fold = Fold {
            opens: false,
            ..fold_of(&was, &gone, at)
        };
        paint(&folded, Some(fold))
    };

    let landed = at(0.0);
    assert_eq!(
        fills(&landed, BLUE),
        [(top(1), 18), (top(2), 18), (top(3), 18)],
        "the section's rows are still all there as the click lands"
    );
    assert!(
        fills(&landed, RED).is_empty(),
        "what comes after it has not come up yet"
    );

    let half = at(0.5);
    assert_eq!(
        fills(&half, BLUE),
        [(top(1), 18), (top(2), 9)],
        "half the section is left"
    );
    assert_eq!(
        fills(&half, RED),
        [(top(1) + 27, 9)],
        "what comes after it rises right under it"
    );

    let shut = at(1.0);
    assert!(fills(&shut, BLUE).is_empty());
    assert_eq!(fills(&shut, RED), [(top(1), 18)]);
}

#[test]
fn a_section_opening_over_more_rows_than_fit_grows_and_pushes_what_follows_out() {
    let (open, folded) = section();
    let gone = going_from(&folded, 1);
    let was = [Some(0), None, None, None];
    let at = |at: f32| paint(&open, Some(fold_of(&was, &gone, at)));

    let landed = at(0.0);
    assert!(
        fills(&landed, BLUE).is_empty(),
        "the section is still shut as the click lands"
    );
    assert_eq!(
        fills(&landed, RED),
        [(top(1), 18)],
        "what came after it is still under the line"
    );

    let half = at(0.5);
    assert_eq!(fills(&half, BLUE), [(top(1), 18), (top(2), 9)]);
    assert_eq!(
        fills(&half, RED),
        [(top(1) + 27, 9)],
        "what came after it is pushed down, half gone"
    );

    let done = at(1.0);
    assert_eq!(
        fills(&done, BLUE),
        [(top(1), 18), (top(2), 18), (top(3), 18)]
    );
    assert!(fills(&done, RED).is_empty());
}

#[test]
fn a_section_opening_between_two_rows_both_frames_have_pushes_the_rows_between_out() {
    let before = lines(&[(0, "line", GREEN), (1, "after", RED), (2, "end", GRAY)]);
    let open = lines(&[
        (0, "line", GREEN),
        (1, "one", BLUE),
        (2, "two", BLUE),
        (3, "end", GRAY),
    ]);
    let gone = going(&before, 1);
    let was = [Some(0), None, None, Some(2)];
    let at = |at: f32| paint(&open, Some(fold_of(&was, &gone, at)));

    let landed = at(0.0);
    assert!(fills(&landed, BLUE).is_empty());
    assert_eq!(fills(&landed, RED), [(top(1), 18)], "still under the line");
    assert_eq!(fills(&landed, GRAY), [(top(2), 18)]);

    let half = at(0.5);
    assert_eq!(fills(&half, BLUE), [(top(1), 18)], "half the section");
    assert_eq!(
        fills(&half, RED),
        [(top(2), 9)],
        "the row it pushes out, under it and half gone"
    );
    assert_eq!(
        fills(&half, GRAY),
        [(top(2) + 9, 18)],
        "the row both frames have comes down by as much"
    );

    let done = at(1.0);
    assert_eq!(fills(&done, BLUE), [(top(1), 18), (top(2), 18)]);
    assert!(fills(&done, RED).is_empty());
    assert_eq!(fills(&done, GRAY), [(top(3), 18)]);
}
