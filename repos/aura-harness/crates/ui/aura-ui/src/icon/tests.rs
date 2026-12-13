use super::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn point_close(a: Point, b: Point) -> bool {
    close(a.x, b.x) && close(a.y, b.y)
}

fn end(segment: &Segment) -> Option<Point> {
    match *segment {
        Segment::MoveTo(p) | Segment::LineTo(p) | Segment::CubicTo(_, _, p) => Some(p),
        Segment::Close => None,
    }
}

#[test]
fn every_icon_parses_and_stays_on_its_grid() {
    for icon in Icon::ALL {
        for data in icon.data() {
            let segments = parse(data).unwrap_or_else(|e| panic!("{icon:?}: {e}"));
            assert!(!segments.is_empty(), "{icon:?}");
        }
        for segment in icon.segments() {
            let points = match segment {
                Segment::MoveTo(p) | Segment::LineTo(p) => vec![p],
                Segment::CubicTo(a, b, c) => vec![a, b, c],
                Segment::Close => vec![],
            };
            for p in points {
                // Arc control points may lean a little past the outline.
                let inside = |v: f32| (-0.5..=GRID + 0.5).contains(&v);
                assert!(inside(p.x) && inside(p.y), "{icon:?} {p:?}");
            }
        }
    }
}

#[test]
fn the_path_commands_read_as_svg_draws_them() {
    let p = Point::new;
    let cases: [(&str, Vec<Segment>); 6] = [
        (
            "M1 2L3 4",
            vec![Segment::MoveTo(p(1.0, 2.0)), Segment::LineTo(p(3.0, 4.0))],
        ),
        (
            // Numbers after a move are lines, relative after `m`.
            "m1,1 2,0 0,2z",
            vec![
                Segment::MoveTo(p(1.0, 1.0)),
                Segment::LineTo(p(3.0, 1.0)),
                Segment::LineTo(p(3.0, 3.0)),
                Segment::Close,
            ],
        ),
        (
            "M10 10H20V30h-5v-5",
            vec![
                Segment::MoveTo(p(10.0, 10.0)),
                Segment::LineTo(p(20.0, 10.0)),
                Segment::LineTo(p(20.0, 30.0)),
                Segment::LineTo(p(15.0, 30.0)),
                Segment::LineTo(p(15.0, 25.0)),
            ],
        ),
        (
            // Packed numbers: `1.5.5` is 1.5 then .5, `-1-2` is -1 then -2.
            "M1.5.5l-1-2",
            vec![Segment::MoveTo(p(1.5, 0.5)), Segment::LineTo(p(0.5, -1.5))],
        ),
        (
            // A smooth cubic mirrors the last control point.
            "M0 0C0 1 1 2 2 2S4 3 4 4",
            vec![
                Segment::MoveTo(p(0.0, 0.0)),
                Segment::CubicTo(p(0.0, 1.0), p(1.0, 2.0), p(2.0, 2.0)),
                Segment::CubicTo(p(3.0, 2.0), p(4.0, 3.0), p(4.0, 4.0)),
            ],
        ),
        (
            // A quadratic is the cubic two thirds of the way to its control.
            "M0 0Q3 3 6 0",
            vec![
                Segment::MoveTo(p(0.0, 0.0)),
                Segment::CubicTo(p(2.0, 2.0), p(4.0, 2.0), p(6.0, 0.0)),
            ],
        ),
    ];
    for (data, want) in cases {
        assert_eq!(parse(data), Ok(want), "{data}");
    }
}

#[test]
fn a_close_goes_back_to_where_the_subpath_started_for_a_relative_move() {
    let segments = parse("M4 4l2 0z m1 1h1").expect("parses");
    assert_eq!(end(&segments[3]), Some(Point::new(5.0, 5.0)));
}

#[test]
fn bad_path_data_is_an_error() {
    assert_eq!(parse("L1 1"), Err(PathError::NoMove { found: 'L' }));
    assert_eq!(parse("M1"), Err(PathError::Number { at: 2 }));
    assert!(matches!(
        parse("M1 1X2"),
        Err(PathError::Unexpected { found: 'X', .. })
    ));
    assert!(parse("M1 1z 2 2").is_err(), "nothing repeats a close");
}

#[test]
fn arcs_end_where_asked_and_pass_through_the_circle() {
    // A half circle of radius 5 from (0, 5) to (10, 5), over the top.
    let segments = parse("M0 5A5 5 0 0 1 10 5").expect("parses");
    assert_eq!(segments.len(), 3, "two quarter turns: {segments:?}");
    assert!(point_close(
        end(&segments[2]).expect("ends"),
        Point::new(10.0, 5.0)
    ));
    let top = end(&segments[1]).expect("ends");
    assert!(point_close(top, Point::new(5.0, 0.0)), "{top:?}");

    // Packed flags, relative, the long way round the other side.
    let segments = parse("M0 5a5,5,0,1,0,10,0").expect("parses");
    let last = segments.last().and_then(end).expect("ends");
    assert!(point_close(last, Point::new(10.0, 5.0)), "{last:?}");
    let bottom = end(&segments[1]).expect("ends");
    assert!(point_close(bottom, Point::new(5.0, 10.0)), "{bottom:?}");

    // A zero radius is a line; ends that meet draw nothing.
    let line = parse("M0 0A0 5 0 0 1 3 4").expect("parses");
    assert_eq!(line[1], Segment::LineTo(Point::new(3.0, 4.0)));
    assert_eq!(parse("M0 0A5 5 0 0 1 0 0").expect("parses").len(), 1);
}

#[test]
fn radii_too_short_are_scaled_to_reach() {
    let segments = parse("M0 0A1 1 0 0 1 10 0").expect("parses");
    let last = segments.last().and_then(end).expect("ends");
    assert!(point_close(last, Point::new(10.0, 0.0)), "{last:?}");
    let middle = end(&segments[1]).expect("ends");
    assert!(point_close(middle, Point::new(5.0, -5.0)), "{middle:?}");
}

#[test]
fn codepoints_round_trip_and_keep_clear_of_the_other_private_ranges() {
    for (index, icon) in (0_u32..).zip(Icon::ALL) {
        let c = icon.codepoint();
        assert_eq!(Icon::from_char(c), Some(icon));
        assert_eq!(u32::from(c), FIRST_CODEPOINT + index, "{icon:?}");
        assert!(u32::from(c) < 0x10_FD00, "{icon:?}");
        assert!(icon.hosted().starts_with(c), "{icon:?}");
        assert_eq!(icon.hosted().trim_end().chars().count(), 1, "{icon:?}");
    }
    assert_eq!(Icon::from_char('+'), None);
    assert_eq!(Icon::from_char('\u{10FD00}'), None);
    assert_eq!(Icon::from_char('\u{10FE00}'), None);
}

#[test]
fn the_fold_chevron_and_submenu_mark_keep_their_terminal_glyphs() {
    assert_eq!(Icon::FoldClosed.fallback(), "▸");
    assert_eq!(Icon::FoldOpen.fallback(), "▾");
    assert_eq!(Icon::Submenu.fallback(), "›");
    // Appended: the icons before them keep their codepoints.
    assert_eq!(u32::from(Icon::Subtract.codepoint()), 0x10_F01B);
    assert_eq!(u32::from(Icon::FoldClosed.codepoint()), 0x10_F01C);
    assert_eq!(Icon::Submenu.segments(), Icon::FoldClosed.segments());
}

#[test]
fn carbons_down_chevron_is_its_right_one_turned_a_quarter() {
    // (x, y) turned 90° clockwise about the grid's centre, y down.
    let turn = |p: Point| Point::new(GRID - p.y, p.x);
    let turned: Vec<Segment> = Icon::FoldClosed
        .segments()
        .into_iter()
        .map(|segment| match segment {
            Segment::MoveTo(p) => Segment::MoveTo(turn(p)),
            Segment::LineTo(p) => Segment::LineTo(turn(p)),
            Segment::CubicTo(a, b, c) => Segment::CubicTo(turn(a), turn(b), turn(c)),
            Segment::Close => Segment::Close,
        })
        .collect();
    let down = Icon::FoldOpen.segments();
    assert_eq!(turned.len(), down.len());
    // The same outline, started from another corner.
    let ends = |segments: &[Segment]| -> Vec<Point> { segments.iter().filter_map(end).collect() };
    let (turned, down) = (ends(&turned), ends(&down));
    for (from, to) in [(&turned, &down), (&down, &turned)] {
        for &p in from {
            assert!(to.iter().any(|&q| point_close(p, q)), "{p:?}");
        }
    }
}

#[test]
fn glyph_picks_hosted_or_fallback() {
    assert_eq!(Icon::Add.glyph(false), "+");
    assert_eq!(Icon::Add.glyph(true), Icon::Add.hosted());
}

#[test]
fn the_laptop_is_appended_after_the_submenu_mark_and_two_columns_wide() {
    assert_eq!(u32::from(Icon::Submenu.codepoint()), 0x10_F01E);
    assert_eq!(u32::from(Icon::Laptop.codepoint()), 0x10_F01F);
    assert_eq!(Icon::Laptop.fallback(), "💻");
    // Two columns either way, as the cloud's mark is.
    assert_eq!(Icon::Laptop.hosted(), "\u{10F01F} ");
    assert_eq!(Icon::Laptop.carbon_name(), "laptop");
    assert_ne!(Icon::Laptop.segments(), Icon::Home.segments());
    assert_ne!(Icon::Laptop.segments(), Icon::Computer.segments());
}

#[test]
fn every_carbon_name_is_in_the_notice() {
    let notice = include_str!("../../assets/carbon/NOTICE.md");
    for icon in Icon::ALL {
        let name = format!("`{}`", icon.carbon_name());
        assert!(notice.contains(&name), "{name} missing from NOTICE.md");
    }
}

#[test]
fn the_queue_icons_are_appended_after_the_laptop_one_column_wide() {
    for (icon, at, fallback, carbon) in [
        (Icon::Pause, 0x10_F020, "\u{23f8}", "pause"),
        (Icon::Play, 0x10_F021, "\u{25b6}", "play"),
        (Icon::TrashCan, 0x10_F022, "\u{232b}", "trash-can"),
    ] {
        assert_eq!(u32::from(icon.codepoint()), at, "{icon:?}");
        assert_eq!(icon.fallback(), fallback, "{icon:?}");
        assert_eq!(icon.fallback().chars().count(), 1, "{icon:?}");
        assert_eq!(icon.hosted().chars().count(), 1, "{icon:?}");
        assert_eq!(icon.carbon_name(), carbon, "{icon:?}");
        assert!(!icon.segments().is_empty(), "{icon:?}");
    }
    assert_ne!(Icon::Pause.segments(), Icon::Stop.segments());
}

#[test]
fn the_check_mark_is_appended_after_the_trash_can_one_column_wide() {
    let check = Icon::Checkmark;
    assert_eq!(u32::from(check.codepoint()), 0x10_F023);
    assert_eq!(check.fallback(), "✓");
    assert_eq!(check.hosted().chars().count(), 1);
    assert_eq!(check.carbon_name(), "checkmark");
    assert!(!check.segments().is_empty());
    assert_eq!(Icon::ALL.get(0x23), Some(&check));
}

#[test]
fn the_activity_pulse_is_appended_after_the_check_mark_one_column_wide() {
    let activity = Icon::Activity;
    assert_eq!(u32::from(activity.codepoint()), 0x10_F024);
    assert_eq!(activity.fallback(), "∿");
    assert_eq!(activity.fallback().chars().count(), 1);
    assert_eq!(activity.hosted().chars().count(), 1);
    assert_eq!(activity.carbon_name(), "activity");
    assert!(!activity.segments().is_empty());
    assert_eq!(Icon::ALL.get(0x24), Some(&activity));
}

#[test]
fn the_launch_arrow_is_appended_after_the_activity_pulse_one_column_wide() {
    let launch = Icon::Launch;
    assert_eq!(u32::from(launch.codepoint()), 0x10_F025);
    assert_eq!(launch.fallback(), "↗");
    assert_eq!(launch.fallback().chars().count(), 1);
    assert_eq!(launch.hosted().chars().count(), 1);
    assert_eq!(launch.carbon_name(), "arrow--up-right");
    assert!(!launch.segments().is_empty());
    assert_eq!(Icon::ALL.get(0x25), Some(&launch));
}

#[test]
fn the_branch_is_appended_after_the_launch_arrow_one_column_wide() {
    let branch = Icon::Branch;
    assert_eq!(u32::from(branch.codepoint()), 0x10_F026);
    assert_eq!(branch.fallback(), "\u{2387}");
    assert_eq!(branch.fallback().chars().count(), 1);
    assert_eq!(branch.hosted().chars().count(), 1);
    assert_eq!(branch.carbon_name(), "branch");
    assert_eq!(Icon::from_char(branch.codepoint()), Some(branch));
    // Three rings and the lines joining them: one outline each.
    let moves = branch
        .segments()
        .iter()
        .filter(|s| matches!(s, Segment::MoveTo(_)))
        .count();
    assert_eq!(moves, 4);
    assert_eq!(Icon::ALL.get(0x26), Some(&branch));
}

#[test]
fn the_workflow_canvas_icons_are_appended_after_the_branch() {
    for (icon, at, fallback, carbon) in [
        (Icon::Ignition, 0x10_F027, "\u{26a1}", "flash"),
        (Icon::InProgress, 0x10_F028, "\u{25d0}", "in-progress"),
        (Icon::Succeeded, 0x10_F029, "\u{2714}", "checkmark--outline"),
        (Icon::Failed, 0x10_F02A, "\u{2717}", "misuse--outline"),
        (Icon::Pending, 0x10_F02B, "\u{22ef}", "pending"),
        (Icon::Idle, 0x10_F02C, "\u{25cb}", "circle-dash"),
        (Icon::Pin, 0x10_F02D, "\u{25cf}", "dot-mark"),
        (Icon::WireEnd, 0x10_F02E, "\u{25b8}", "caret--right"),
    ] {
        assert_eq!(u32::from(icon.codepoint()), at, "{icon:?}");
        assert_eq!(icon.fallback(), fallback, "{icon:?}");
        assert_eq!(icon.carbon_name(), carbon, "{icon:?}");
        assert_eq!(Icon::from_char(icon.codepoint()), Some(icon));
        assert!(!icon.segments().is_empty(), "{icon:?}");
    }
    // The flash is an emoji, two columns in a terminal: hosted takes as many.
    assert_eq!(Icon::Ignition.hosted(), "\u{10F027} ");
    assert_eq!(Icon::Pin.hosted().chars().count(), 1);
    assert_eq!(Icon::ALL.get(0x2E), Some(&Icon::WireEnd));
    assert_ne!(Icon::Succeeded.segments(), Icon::Checkmark.segments());
}

#[test]
fn the_back_arrow_is_appended_after_the_wire_end_one_column_wide() {
    let back = Icon::Back;
    assert_eq!(u32::from(back.codepoint()), 0x10_F02F);
    assert_eq!(back.fallback(), "\u{2190}");
    assert_eq!(back.fallback().chars().count(), 1);
    assert_eq!(back.hosted().chars().count(), 1);
    assert_eq!(back.carbon_name(), "arrow--left");
    assert!(!back.segments().is_empty());
    assert_eq!(Icon::ALL.get(0x2F), Some(&back));
}

#[test]
fn the_code_icon_is_appended_after_the_back_arrow_one_column_wide() {
    let code = Icon::Code;
    assert_eq!(u32::from(code.codepoint()), 0x10_F030);
    // A lambda: one column in every terminal font, as the dock's others.
    assert_eq!(code.fallback(), "\u{3bb}");
    assert_eq!(code.hosted(), "\u{10F030}");
    assert_eq!(code.carbon_name(), "code");
    // The two chevrons and the slash between them.
    assert_eq!(code.data().len(), 3);
    assert!(!code.segments().is_empty());
    assert_eq!(Icon::ALL.get(0x30), Some(&code));
}

#[test]
fn the_chip_is_appended_after_code_and_takes_the_same_space_as_cloud() {
    let chip = Icon::Chip;
    assert_eq!(Icon::ALL.get(0x31), Some(&chip));
    assert_eq!(chip.glyph(true), "\u{10F031}");
    assert_eq!(chip.glyph(false), "▣");
    for hosted in [false, true] {
        assert_eq!(
            chip.glyph(hosted).chars().count(),
            Icon::Cloud.glyph(hosted).chars().count()
        );
    }
    assert_eq!(chip.carbon_name(), "chip");
    // The inner die and the package with its pins.
    assert_eq!(chip.data().len(), 2);
    assert!(!chip.segments().is_empty());
    assert_ne!(chip.segments(), Icon::Cloud.segments());
}

#[test]
fn the_external_link_icon_is_a_bare_arrow() {
    let segments = Icon::Launch.segments();
    let want = parse("M10 6 10 8 22.59 8 6 24.59 7.41 26 24 9.41 24 22 26 22 26 6 10 6z");
    assert_eq!(Ok(segments.clone()), want);
    // One outline: no second shape for a box around the arrow.
    let moves = segments
        .iter()
        .filter(|s| matches!(s, Segment::MoveTo(_)))
        .count();
    assert_eq!(moves, 1, "{segments:?}");
    let points: Vec<Point> = segments.iter().filter_map(end).collect();
    for p in &points {
        let inside = |v: f32| (6.0..=26.0).contains(&v);
        assert!(inside(p.x) && inside(p.y), "{p:?}");
    }
    // The arrowhead's corner points up and to the right.
    assert!(points
        .iter()
        .any(|&p| point_close(p, Point::new(26.0, 6.0))));
}
