use super::*;

fn area(width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(0.0, 40.0), Size::new(width, height))
}

fn end(rect: Rectangle) -> f32 {
    rect.x + rect.width
}

fn end_y(rect: Rectangle) -> f32 {
    rect.y + rect.height
}

fn size_of(rect: Rectangle) -> (u32, u32) {
    (rect.width as u32, rect.height as u32)
}

#[test]
fn a_row_that_fits_is_centred_with_the_plus_card_last() {
    let area = area(1320.0, 820.0);
    let row = Row::of(area, 3, 0.0, 20.0);
    assert_eq!(row.slots.len(), 3);
    let left = row.slots[0].x - area.x;
    let right = end(area) - end(row.new);
    assert!((left - right).abs() <= 1.5, "{left} {right}");
    for pair in row.slots.windows(2) {
        assert!(pair[1].x > end(pair[0]), "slots don't touch");
    }
    assert!(row.new.x > end(row.slots[2]));
    assert!(row.new.width < row.slots[1].width);
    let (w, h) = row.thumb;
    assert!(w as f32 <= 1320.0 * MOST_SHARE);
    let aspect = (w as f32 / h as f32) / (1320.0 / 820.0);
    assert!((aspect - 1.0).abs() < 0.02, "the desktop's shape");
    for slot in &row.slots {
        let middle = slot.center_y() + row.label / 2.0;
        assert!((middle - area.center_y()).abs() <= 1.0, "{slot:?}");
    }
}

#[test]
fn a_row_too_wide_scrolls_to_the_front_desktop() {
    let area = area(1000.0, 700.0);
    let first = Row::of(area, 12, 0.0, 20.0);
    assert!(first.slots[0].x >= area.x, "starts at the left end");
    assert!(end(first.new) > end(area), "runs past the right end");
    assert_eq!(first.thumb.0, (1000.0 * LEAST_SHARE) as u32);

    let middle = Row::of(area, 12, 6.0, 20.0);
    let slot = middle.slots[6];
    assert!((slot.center_x() - area.center_x()).abs() <= 1.0);

    let last = Row::of(area, 12, 11.0, 20.0);
    assert!(end(last.new) <= end(area), "the + card in view");
    assert!(last.slots[11].x > area.x);
}

#[test]
fn thumbnails_stay_within_the_atlas_on_a_wide_display() {
    let row = Row::of(area(5120.0, 2800.0), 2, 0.0, 40.0);
    assert!(row.front_thumb.0 as f32 <= MOST_PIXELS, "{row:?}");
    assert!(row.thumb.0 < row.front_thumb.0);
    let row = Row::of(area(300.0, 60.0), 4, 0.0, 20.0);
    assert!(row.thumb.0 >= 8 && row.thumb.1 >= 1, "{row:?}");
}

/// For one desktop to a dozen, in a large and a small window: the one
/// in front is `FRONT_SCALE` times the others, every slot is apart from
/// the next, the `+` card comes last, and every slot with its number
/// fits between the bar and the bottom.
#[test]
fn the_desktop_in_front_is_larger_and_the_others_sit_round_it() {
    for (width, height) in [(1320.0, 820.0), (800.0, 500.0)] {
        let area = area(width, height);
        for count in [1, 2, 3, 5, 12] {
            let front = count / 2;
            let row = Row::of(area, count, front as f32, 20.0);
            let case = format!("{count} in {width}x{height}");
            assert_eq!(row.slots.len(), count, "{case}");
            assert_eq!(size_of(row.slots[front]), row.front_thumb, "{case}");
            let (small, big) = (row.thumb, row.front_thumb);
            let scale = |a: u32, b: u32| b as f32 / a as f32;
            assert!((scale(small.0, big.0) - FRONT_SCALE).abs() < 0.02, "{case}");
            assert!((scale(small.1, big.1) - FRONT_SCALE).abs() < 0.03, "{case}");
            assert!(big.0 as f32 <= MOST_PIXELS, "{case}");
            for (index, slot) in row.slots.iter().enumerate() {
                if index != front {
                    assert_eq!(size_of(*slot), small, "{case}: slot {index}");
                }
                assert!(slot.y >= area.y, "{case}: slot {index}");
                assert!(end_y(*slot) + row.label <= end_y(area), "{case}: {index}");
            }
            for pair in row.slots.windows(2) {
                assert!(pair[1].x > end(pair[0]), "{case}: no overlap");
            }
            let last = row.slots[count - 1];
            assert!(row.new.x > end(last), "{case}: the + card last");
        }
    }
}

#[test]
fn one_desktop_is_a_single_large_slot_in_the_middle() {
    let area = area(1320.0, 820.0);
    let row = Row::of(area, 1, 0.0, 20.0);
    assert_eq!(size_of(row.slots[0]), row.front_thumb);
    let left = row.slots[0].x - area.x;
    let right = end(area) - end(row.new);
    assert!((left - right).abs() <= 1.5, "{left} {right}");
}

#[test]
fn halfway_through_a_glide_the_two_desktops_share_the_size() {
    let area = area(1320.0, 820.0);
    let row = Row::of(area, 3, 0.5, 20.0);
    let (first, second) = (row.slots[0], row.slots[1]);
    assert_eq!(size_of(first), size_of(second));
    assert!(first.width > row.thumb.0 as f32 && first.width < row.front_thumb.0 as f32);
    assert_eq!(size_of(row.slots[2]), row.thumb);
}

#[test]
fn a_row_that_fits_holds_still_as_the_front_glides() {
    let area = area(1320.0, 820.0);
    let at_rest = Row::of(area, 3, 0.0, 20.0);
    for front in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0] {
        let row = Row::of(area, 3, front, 20.0);
        assert!(
            (row.slots[0].x - at_rest.slots[0].x).abs() <= 1.0,
            "{front}"
        );
        assert!((end(row.new) - end(at_rest.new)).abs() <= 1.0, "{front}");
    }
}

#[test]
fn points_hit_the_desktop_or_card_they_are_over() {
    let row = Row::of(area(1320.0, 820.0), 3, 0.0, 20.0);
    let centre = |rect: Rectangle| Point::new(rect.center_x(), rect.center_y());
    assert_eq!(row.hit(centre(row.slots[1])), Some(Spot::Desktop(1)));
    let under = Point::new(row.slots[2].center_x(), end_y(row.slots[2]) + 5.0);
    assert_eq!(row.hit(under), Some(Spot::Desktop(2)), "its number");
    assert_eq!(row.hit(centre(row.new)), Some(Spot::New));
    let between = Point::new(end(row.slots[0]) + 2.0, row.slots[0].center_y());
    assert_eq!(row.hit(between), None);
    assert_eq!(row.hit(Point::new(5.0, 45.0)), None, "the backdrop");
    assert_eq!(row.anchor(1), Some(row.slots[1]));
    assert_eq!(row.anchor(3), None);
}

#[test]
fn laying_out_again_keeps_the_room_and_follows_what_changed() {
    let area = area(1000.0, 700.0);
    let mut row = Row::of(area, 12, 0.0, 20.0);
    let room = row.slots.as_ptr();
    row.lay_out(area, 12, 0.0, 20.0);
    assert_eq!(row, Row::of(area, 12, 0.0, 20.0), "the same for the same");
    row.lay_out(area, 12, 6.0, 20.0);
    assert_eq!(row, Row::of(area, 12, 6.0, 20.0), "scrolled with the front");
    row.lay_out(area, 3, 1.0, 20.0);
    assert_eq!(row, Row::of(area, 3, 1.0, 20.0), "fewer desktops");
    assert_eq!(row.slots.as_ptr(), room, "in the same room");
}
