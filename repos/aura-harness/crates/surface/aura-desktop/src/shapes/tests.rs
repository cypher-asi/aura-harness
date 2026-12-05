use super::cells::box_edges;
use super::*;
use crate::geom::Point;
use crate::scene::Fill;
use crate::text::TextSystem;
use ratatui::symbols::pixel::OCTANTS;

const WHITE: [u8; 4] = [255; 4];

fn cell(x: f32, y: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width: 8.4,
        height: 18.0,
    }
}

/// How much of pixel `(x, y)` the quads cover, 0 to 255.
fn coverage(quads: &[Quad], atlas: &Atlas, x: i32, y: i32) -> u8 {
    quads
        .iter()
        .filter(|q| x >= q.x && y >= q.y && x < q.x + q.w as i32 && y < q.y + q.h as i32)
        .map(|q| match q.fill {
            Fill::Solid => q.color[3],
            _ => {
                let (u, v) = (q.u + (x - q.x) as u32, q.v + (y - q.y) as u32);
                atlas.pixels()[((v * atlas.size().0 + u) * 4 + 3) as usize]
            }
        })
        .max()
        .unwrap_or(0)
}

fn drawn(c: char, at: Rectangle) -> (Vec<Quad>, TextSystem) {
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    assert!(draw(&mut quads, text.atlas_mut(), c, at, WHITE), "{c}");
    (quads, text)
}

#[test]
fn box_corners_point_into_the_box() {
    assert_eq!(box_edges('┌'), Some([0, 1, 1, 0]));
    assert_eq!(box_edges('┘'), Some([1, 0, 0, 1]));
    assert_eq!(box_edges('┼'), Some([1, 1, 1, 1]));
    assert_eq!(box_edges('━'), Some([0, 2, 0, 2]));
    assert_eq!(box_edges('a'), None);
}

#[test]
fn every_shape_the_ui_uses_is_drawn_and_letters_are_left_to_the_font() {
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    let shapes = "─━│┃┌┐└┘┏┓┗┛├┤┬┴┼╭╮╯╰═║╔╗╚╝▀▄█▌▐░▒▓▖▟⠿⣿\
                  ✓✔✗✘✕✖▸►▶◂◄◀▾▼▴▲◦○◔◕●◐◑◒◓◇◆◈■□▪▫▰▱⊘‖⏱⬢☐☒▣";
    for c in shapes.chars() {
        quads.clear();
        assert!(
            draw(&mut quads, text.atlas_mut(), c, cell(16.8, 36.0), WHITE),
            "{c} falls back to the font"
        );
        assert!(!quads.is_empty(), "{c} draws nothing");
    }
    for c in "aZ9 é→".chars() {
        assert!(!draw(
            &mut quads,
            text.atlas_mut(),
            c,
            cell(0.0, 0.0),
            WHITE
        ));
    }
    quads.clear();
    assert!(draw(
        &mut quads,
        text.atlas_mut(),
        '\u{2800}',
        cell(0.0, 0.0),
        WHITE
    ));
    assert!(quads.is_empty(), "blank braille has no dots");
}

#[test]
fn the_cloud_icon_is_an_outline_hollow_inside() {
    // At 8.4 × 18 the icon is 16 px, centered on the cell's right edge:
    // its square runs from (17, 37) to (33, 53).
    let c = aura_ui::icon::Icon::Cloud.codepoint();
    let (quads, text) = drawn(c, cell(16.8, 36.0));
    let at = |x: i32, y: i32| coverage(&quads, text.atlas(), x, y);
    assert_eq!(at(25, 46), 0, "the inside is left empty");
    assert!(at(25, 50).max(at(25, 51)) > 128, "the base is filled");
    let left = (17..=19).flat_map(|x| (46..=48).map(move |y| (x, y)));
    let left = left.map(|(x, y)| at(x, y)).max().unwrap_or(0);
    assert!(left > 128, "the left side is filled");
}

#[test]
fn the_exact_context_rings_are_sketched_and_the_characters_past_them_are_not() {
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    for percent in [0, 1, 25, 50, 99, 100] {
        let c = aura_ui_terminal::ring_symbol(percent, true);
        quads.clear();
        assert!(
            draw(&mut quads, text.atlas_mut(), c, cell(16.8, 36.0), WHITE),
            "{percent}% falls back to the font"
        );
        assert!(!quads.is_empty(), "{percent}% draws nothing");
    }
    let past = char::from_u32(u32::from(aura_ui_terminal::ring_symbol(100, true)) + 1);
    let past = past.expect("a character");
    assert!(!draw(
        &mut quads,
        text.atlas_mut(),
        past,
        cell(0.0, 0.0),
        WHITE
    ));
}

#[test]
fn a_fold_chevron_is_two_strokes_as_tall_as_capitals_open_on_the_side_it_points_from() {
    // At 8.4 × 18 the chevron is 9.2 px long, around the cell's middle,
    // (21, 45).
    let (quads, text) = drawn('▸', cell(16.8, 36.0));
    let at = |x: i32, y: i32| coverage(&quads, text.atlas(), x, y);
    assert!(
        at(19, 41) > 128 && at(19, 48) > 128,
        "the arms reach far up and down"
    );
    assert!(
        at(22, 44) > 128 && at(22, 45) > 128,
        "they meet on the right"
    );
    assert_eq!(at(19, 45), 0, "open on the left");

    let (quads, text) = drawn('▾', cell(16.8, 36.0));
    let at = |x: i32, y: i32| coverage(&quads, text.atlas(), x, y);
    assert!(
        at(17, 43) > 128 && at(24, 43) > 128,
        "the arms reach across the cell"
    );
    assert!(at(20, 46) > 128 && at(21, 46) > 128, "they meet below");
    assert_eq!(at(21, 43), 0, "open on top");
}

#[test]
fn a_turning_chevron_is_a_character_for_each_step_from_right_to_down() {
    assert_eq!(chevron_degrees('▸'), Some(0.0));
    assert_eq!(chevron_degrees('▾'), Some(90.0));
    assert_eq!(
        chevron_degrees(chevron_in(ChevronFace::Sketched, 0.0)),
        Some(0.0)
    );
    assert_eq!(
        chevron_degrees(chevron_in(ChevronFace::Sketched, 44.0)),
        Some(44.0)
    );
    assert_eq!(
        chevron_degrees(chevron_in(ChevronFace::Sketched, 120.0)),
        Some(90.0),
        "down is as far as it goes"
    );
    // Turned 46°, one arm is about upright and the other about level.
    let (quads, text) = drawn(chevron_in(ChevronFace::Sketched, 45.0), cell(16.8, 36.0));
    let at = |x: i32, y: i32| coverage(&quads, text.atlas(), x, y);
    assert!(
        at(22, 42) > 128 && at(18, 46) > 128,
        "half way it points down and right"
    );
    let past = char::from_u32(u32::from(chevron_in(ChevronFace::Sketched, 90.0)) + 1)
        .expect("a character");
    assert!(!is_sketched(past));
}

#[test]
fn a_fold_arrow_is_either_face_and_turns_in_its_own() {
    let closed = Icon::FoldClosed.hosted();
    let open = Icon::FoldOpen.hosted();
    assert_eq!(fold_arrow("▸"), Some((false, ChevronFace::Sketched)));
    assert_eq!(fold_arrow("▾"), Some((true, ChevronFace::Sketched)));
    assert_eq!(fold_arrow(closed), Some((false, ChevronFace::Carbon)));
    assert_eq!(fold_arrow(open), Some((true, ChevronFace::Carbon)));
    assert_eq!(fold_arrow(Icon::Submenu.hosted()), None, "not a fold");
    assert_eq!(fold_arrow("▸ "), None);
    for face in [ChevronFace::Sketched, ChevronFace::Carbon] {
        for degrees in [0.0, 2.0, 44.0, 90.0] {
            let c = chevron_in(face, degrees);
            assert!(is_chevron(c), "{face:?} {degrees}");
            let back = match face {
                ChevronFace::Sketched => chevron_degrees(c),
                ChevronFace::Carbon => carbon_turn_degrees(c),
            };
            assert_eq!(back, Some(degrees), "{face:?}");
        }
    }
    assert_eq!(
        chevron_in(ChevronFace::Carbon, 120.0),
        chevron_in(ChevronFace::Carbon, 90.0)
    );
    assert!(is_chevron(closed.chars().next().unwrap()));
    assert!(!is_chevron('›'));
    // The turning range stays clear of the icons and the sketched chevron.
    let last = u32::from(chevron_in(ChevronFace::Carbon, 90.0));
    assert!(last < u32::from(chevron_in(ChevronFace::Sketched, 0.0)));
    assert!(Icon::from_char(chevron_in(ChevronFace::Carbon, 0.0)).is_none());
}

#[test]
fn the_context_ring_fills_clockwise_from_the_top_over_a_faint_track() {
    // At 8.4 × 18 the ring is centered on the right edge of the cell,
    // (25.2, 45), its stroke 3.4 to 5.4 px out: pixels wholly on it up to
    // the right, down to the left, down to the right and up to the left.
    let quadrants = [(27, 41), (22, 48), (27, 48), (22, 41)];
    let ring = |percent| {
        let (quads, text) = drawn(
            aura_ui_terminal::ring_symbol(percent, true),
            cell(16.8, 36.0),
        );
        let at = |(x, y)| coverage(&quads, text.atlas(), x, y);
        (quadrants.map(at), at((25, 45)))
    };
    let filled = |coverage: u8| coverage > 200;
    let faint = |coverage: u8| (40..=120).contains(&coverage);

    let ([arc, track, ..], middle) = ring(25);
    assert!(filled(arc), "a quarter round from the top: {arc}");
    assert!(faint(track), "the rest is the track: {track}");
    assert_eq!(middle, 0, "hollow");

    let (empty, _) = ring(0);
    assert!(empty.into_iter().all(faint), "only the track: {empty:?}");
    let (full, _) = ring(100);
    assert!(full.into_iter().all(filled), "all the way round: {full:?}");
    let (half, _) = ring(50);
    assert!(
        filled(half[0]) && filled(half[2]),
        "the right half: {half:?}"
    );
    assert!(faint(half[1]) && faint(half[3]), "{half:?}");
}

#[test]
fn a_light_line_is_one_pixel_through_the_middle_joined_to_its_neighbors() {
    let (quads, text) = drawn('─', cell(8.4, 18.0));
    assert!(quads.iter().all(|q| q.fill == Fill::Solid));
    let row = |y: i32| -> Vec<i32> {
        (0..30)
            .filter(|x| coverage(&quads, text.atlas(), *x, y) > 0)
            .collect()
    };
    // From half a pixel before the cell (7.9) to half a pixel after
    // (17.3): the pixels whose centers are in between.
    assert_eq!(row(27), (8..17).collect::<Vec<_>>());
    assert!(row(26).is_empty() && row(28).is_empty());

    let (corner, text) = drawn('┌', cell(0.0, 0.0));
    assert_eq!(coverage(&corner, text.atlas(), 4, 9), 255, "the bend");
    assert_eq!(coverage(&corner, text.atlas(), 8, 9), 255, "right arm");
    assert_eq!(coverage(&corner, text.atlas(), 4, 17), 255, "down arm");
    assert_eq!(coverage(&corner, text.atlas(), 0, 9), 0, "no left arm");
    assert_eq!(coverage(&corner, text.atlas(), 4, 0), 0, "no up arm");
}

#[test]
fn every_octant_is_drawn_as_its_pattern() {
    for (bits, &c) in OCTANTS.iter().enumerate() {
        let mut text = TextSystem::new();
        let mut quads = Vec::new();
        assert!(
            c == ' ' || draw(&mut quads, text.atlas_mut(), c, cell(0.0, 0.0), WHITE),
            "{c} falls back to the font"
        );
        // A pixel inside each eighth of the 8.4×18 cell.
        for i in 0..8 {
            let (x, y) = (if i % 2 == 0 { 2 } else { 6 }, 2 + 4 * (i / 2) + i / 4);
            let on = bits & (1 << i) != 0;
            assert_eq!(
                coverage(&quads, text.atlas(), x, y) > 0,
                on,
                "{c} ({bits:08b}) eighth {i}"
            );
        }
    }
}

#[test]
fn shades_are_the_color_made_fainter() {
    let (quads, _) = drawn('▒', cell(0.0, 0.0));
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].color, [255, 255, 255, 128]);
    assert_eq!((quads[0].w, quads[0].h), (8, 18));
    let (full, _) = drawn('█', cell(0.0, 0.0));
    assert_eq!((full[0].x, full[0].w, full[0].h), (0, 9, 18));
}

#[test]
fn a_rounded_corner_meets_the_lines_beside_and_below_it() {
    let (quads, text) = drawn('╭', cell(0.0, 0.0));
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].fill, Fill::Mask);
    let at = |x: i32, y: i32| coverage(&quads, text.atlas(), x, y);
    assert!(at(8, 9) > 128, "where `─` continues: {}", at(8, 9));
    assert_eq!(at(4, 17), 255, "where `│` continues");
    assert_eq!(at(4, 9), 0, "the corner itself is cut");
    assert!(at(5, 10) > 0, "the curve passes inside it");
    assert_eq!(at(1, 9), 0);
    assert_eq!(at(4, 2), 0);
}

#[test]
fn a_symbol_is_drawn_once_for_each_place_in_a_pixel() {
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    for x in [0.0, 42.0, 84.0, 8.4] {
        assert!(draw(
            &mut quads,
            text.atlas_mut(),
            '✓',
            cell(x, 54.0),
            WHITE
        ));
    }
    let [first, fifth, tenth, second] = quads[..] else {
        panic!("one quad each: {quads:?}");
    };
    // Columns 0, 5 and 10 start on whole pixels; column 1 doesn't.
    assert_eq!((first.u, first.v), (fifth.u, fifth.v));
    assert_eq!((first.u, first.v), (tenth.u, tenth.v));
    assert_eq!((fifth.x - first.x, tenth.x - first.x), (42, 84));
    assert_ne!((first.u, first.v), (second.u, second.v));
    assert!(first.y >= 54 && first.y + first.h as i32 <= 72, "{first:?}");
    assert!(first.x >= 0 && first.x + first.w as i32 <= 9, "{first:?}");

    let mut ink = 0_u32;
    for y in first.y..first.y + first.h as i32 {
        for x in first.x..first.x + first.w as i32 {
            ink += u32::from(coverage(&quads[..1], text.atlas(), x, y));
        }
    }
    assert!(ink > 255 * 6, "a check mark's worth of ink: {ink}");
}

#[test]
fn an_upright_lines_edges_are_where_its_stroke_is_inked() {
    let at = cell(16.8, 36.0);
    let lines = [
        ('│', Side::Left),
        ('│', Side::Right),
        ('┃', Side::Left),
        ('┤', Side::Right),
        ('├', Side::Left),
    ];
    for (c, inner) in lines {
        let (x0, x1) = upright_line(c, at, inner).unwrap_or_else(|| panic!("{c}"));
        let (quads, text) = drawn(c, at);
        // Above the middle, where only the upright stroke is.
        let inked = |x: f32| coverage(&quads, text.atlas(), x as i32, 38) > 0;
        assert!(inked(x0) && inked(x1 - 1.0), "{c}: {x0}..{x1}");
        assert!(!inked(x0 - 1.0) && !inked(x1), "{c}: {x0}..{x1}");
    }
    assert_eq!(upright_line('├', at, Side::Right), None, "it branches in");
    assert_eq!(upright_line('┤', at, Side::Left), None);
    assert_eq!(upright_line('─', at, Side::Left), None, "nothing upright");
    assert_eq!(upright_line('┐', at, Side::Left), None, "half way down");
    assert_eq!(upright_line('╭', at, Side::Right), None);
    assert_eq!(upright_line('a', at, Side::Right), None);
}

#[test]
fn a_horizontal_lines_edges_are_where_its_stroke_is_inked() {
    let at = cell(16.8, 36.0);
    // Each line's arm away from the middle, where only it is inked.
    for (c, x) in [('─', 18), ('├', 24), ('┤', 18), ('┴', 18), ('━', 24)] {
        let (y0, y1) = horizontal_line(c, at).unwrap_or_else(|| panic!("{c}"));
        let (quads, text) = drawn(c, at);
        let inked = |y: f32| coverage(&quads, text.atlas(), x, y as i32) > 0;
        assert!(inked(y0) && inked(y1 - 1.0), "{c}: {y0}..{y1}");
        assert!(!inked(y0 - 1.0) && !inked(y1), "{c}: {y0}..{y1}");
    }
    assert_eq!(horizontal_line('│', at), None, "nothing sideways");
    assert_eq!(horizontal_line('a', at), None);
    assert_eq!(horizontal_line(' ', at), None);
}

#[test]
fn arcs_turn_corners_on_the_circle_touching_both_legs() {
    let mut outline = Outline::new();
    outline.move_to(Point::new(0.0, 10.0));
    outline.arc_to(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 4.0);
    let end = outline.at.expect("an arc");
    assert!((end.x - 4.0).abs() < 1e-3 && end.y.abs() < 1e-3, "{end:?}");
    let path = outline.path.finish().expect("a path");
    // Around (4, 4): the bounds stop at the legs.
    let bounds = path.bounds();
    assert!(bounds.left().abs() < 1e-3 && bounds.top().abs() < 1e-3);
    assert!((bounds.bottom() - 10.0).abs() < 1e-3);
}

#[test]
fn a_popup_edge_is_a_bar_three_light_lines_thick_flush_with_its_outer_sides() {
    use aura_ui::popup::PopupEdge;
    let at = cell(16.8, 36.0);
    let (x0, y0) = (17, 36);
    let (x1, y1) = (25, 54);
    let ink = |c: PopupEdge| {
        let hosted = c.hosted().chars().next().unwrap();
        let (quads, text) = drawn(hosted, at);
        assert!(quads.iter().all(|q| q.fill == Fill::Solid), "{c:?}");
        move |x: i32, y: i32| coverage(&quads, text.atlas(), x, y)
    };

    let top = ink(PopupEdge::Top);
    for x in x0..x1 {
        assert_eq!(
            (top(x, y0), top(x, y0 + 2), top(x, y0 + 3)),
            (255, 255, 0),
            "{x}"
        );
    }
    assert_eq!(top(x0 + 4, y1 - 1), 0, "nothing inside");

    let left = ink(PopupEdge::Left);
    for y in y0..y1 {
        assert_eq!(
            (left(x0, y), left(x0 + 2, y), left(x0 + 3, y)),
            (255, 255, 0)
        );
    }

    let corner = ink(PopupEdge::BottomRight);
    assert_eq!(corner(x1 - 1, y0), 255, "down its right side");
    assert_eq!(corner(x0, y1 - 1), 255, "along its bottom");
    assert_eq!(corner(x1 - 3, y1 - 3), 255);
    assert_eq!(corner(x1 - 4, y1 - 4), 0, "square inside the corner");
}
