//! Where the caret and the input method's window go: across wide
//! characters and wrapped rows, inside the box, after the input scrolls
//! and the window changes size, and what the window is told.

use super::*;

/// The x of the caret, where the input method's window goes.
fn caret_x(stage: &mut Stage) -> f32 {
    area(stage).0.x
}

#[test]
fn wide_characters_wrap_and_the_caret_follows_them() {
    let mut stage = native();
    let word = "\u{65e5}\u{672c}\u{8a9e}"; // 日本語
    for _ in 0..40 {
        preedit(&mut stage, word, Some(word.len()));
        commit(&mut stage, word);
    }
    assert_eq!(input(&stage).chars().count(), 120);
    draw(&mut stage);
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
    assert!(hosted.rows.len() > 1, "wrapped: {} rows", hosted.rows.len());
    for pair in hosted.rows.windows(2) {
        let chars = pair[0].text().chars().count();
        assert_eq!(pair[1].start, pair[0].start + chars, "rows follow on");
    }
    let last = hosted.rows.len() - 1;
    let end = hosted.rows[last].text().len();
    assert_eq!(
        hosted.caret,
        Some((last, end)),
        "at the end of the last row"
    );
    let (at, _) = area(&mut stage);
    assert!(inside(row(&stage, last), at), "on the last row: {at:?}");

    press(&mut stage, NamedKey::Backspace);
    assert_eq!(input(&stage).chars().count(), 119, "one character");
    press(&mut stage, NamedKey::ArrowLeft);
    preedit(&mut stage, "\u{3058}", Some(3));
    commit(&mut stage, "\u{5b57}"); // 字
    let chars: Vec<char> = input(&stage).chars().collect();
    assert_eq!(chars.len(), 120);
    assert_eq!(chars[118], '\u{5b57}', "before the last character");
}

#[test]
fn the_input_methods_window_follows_the_caret() {
    let mut stage = native();
    typed(&mut stage, "ab");
    let after_ab = caret_x(&mut stage);
    typed(&mut stage, "cd");
    let after_abcd = caret_x(&mut stage);
    assert!(after_abcd > after_ab, "moves right as text is typed");

    let nihon = "\u{306b}\u{307b}\u{3093}";
    preedit(&mut stage, nihon, Some(0));
    let start = caret_x(&mut stage);
    assert!((start - after_abcd).abs() <= 1.0, "at the preedit's start");
    preedit(&mut stage, nihon, Some(9));
    let end = caret_x(&mut stage);
    assert!(end > start, "at the preedit's caret");
    let (_, size) = area(&mut stage);
    let [_, top, _, bottom] = row(&stage, 0);
    assert!(
        (size.height - (bottom - top)).abs() < 0.5,
        "the row's height"
    );
}

#[test]
fn a_preedit_caret_past_its_text_stays_at_its_end() {
    let mut stage = native();
    typed(&mut stage, "ab");
    press(&mut stage, NamedKey::ArrowLeft);
    let nihon = "\u{306b}\u{307b}\u{3093}";
    preedit(&mut stage, nihon, Some(nihon.len()));
    let end = caret_x(&mut stage);
    preedit(&mut stage, nihon, Some(99));
    assert_eq!(caret_x(&mut stage), end, "not after the b");
    // Inside a character: before it.
    preedit(&mut stage, nihon, Some(4));
    let inside_one = caret_x(&mut stage);
    preedit(&mut stage, nihon, Some(3));
    assert_eq!(caret_x(&mut stage), inside_one);
}

#[test]
fn a_long_preedit_keeps_the_caret_in_the_box() {
    let mut stage = native();
    let long = "\u{3042}".repeat(200);
    preedit(&mut stage, &long, Some(long.len()));
    let (at, _) = area(&mut stage);
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
    let (caret_row, _) = hosted.caret.expect("the caret is shown");
    assert!(caret_row > 0, "it wrapped");
    let frame = row(&stage, caret_row);
    assert!(inside(frame, at), "{at:?} in {frame:?}");
    assert_eq!(input(&stage), "", "not typed");
}

#[test]
fn the_input_methods_window_follows_wrapping_and_scrolling() {
    let mut stage = native();
    typed(&mut stage, "word");
    typed(&mut stage, &" word".repeat(400));
    let wrapped = area(&mut stage).0;
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
    let (caret_row, _) = hosted.caret.expect("the caret is shown");
    assert!(caret_row > 0, "on a wrapped row");
    assert!(hosted.rows[0].start > 0, "the box scrolled to the caret");
    assert!(inside(row(&stage, caret_row), wrapped), "{wrapped:?}");

    // Ctrl+Up takes the caret to the start and the box scrolls there.
    press_with(
        &mut stage,
        ModifiersState::CONTROL,
        Press::of(NamedKey::ArrowUp),
    );
    let top = area(&mut stage).0;
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
    assert_eq!(hosted.rows[0].start, 0, "scrolled to the start");
    assert_eq!(hosted.caret, Some((0, 0)));
    assert!(top.y < wrapped.y, "back up: {top:?}");
    assert!(inside(row(&stage, 0), top), "on the box's first row");
    preedit(&mut stage, "\u{306b}", Some(3));
    assert!(
        inside(row(&stage, 0), area(&mut stage).0),
        "composing there"
    );
    commit(&mut stage, "\u{306b}");
    assert!(input(&stage).starts_with("\u{306b}word"), "typed there");
}

#[test]
fn the_input_methods_window_stays_on_the_caret_as_the_window_changes() {
    let mut stage = native();
    typed(&mut stage, "hello");
    for (size, scale) in [
        (Size::new(700.0, 420.0), 1.0),
        (Size::new(1400.0, 840.0), 2.0),
    ] {
        stage.shell.resized(size, scale);
        preedit(&mut stage, "\u{306b}", Some(3));
        let (at, caret) = area(&mut stage);
        let frame = row(&stage, 0);
        assert!(inside(frame, at), "{at:?} in {frame:?} at {scale}");
        assert!(at.x < size.width && at.y + caret.height <= size.height);
        commit(&mut stage, "\u{306b}");
    }
    assert_eq!(input(&stage), "hello\u{306b}\u{306b}");
}

#[test]
fn the_window_is_told_only_what_changed() {
    let mut state = ImeState::default();
    let caret = Size::new(1.0, 18.0);
    let at = (Point::new(10.0, 20.0), caret);
    let allowed = ImeRequests {
        allow: Some(true),
        area: Some(at),
    };
    assert_eq!(state.requests(true, Some(at), false), allowed);
    assert_eq!(
        state.requests(true, Some(at), false),
        ImeRequests::default()
    );
    let moved = (Point::new(30.0, 20.0), caret);
    let asked = state.requests(true, Some(moved), false);
    assert_eq!(asked.area, Some(moved));
    assert_eq!(asked.allow, None);

    // The input box went: no input method, and no area for it.
    let gone = ImeRequests {
        allow: Some(false),
        area: None,
    };
    assert_eq!(state.requests(false, Some(moved), false), gone);
    assert_eq!(state.requests(false, None, false), ImeRequests::default());
    // Back: allowed, and told where again.
    let back = ImeRequests {
        allow: Some(true),
        area: Some(moved),
    };
    assert_eq!(state.requests(true, Some(moved), false), back);
}

#[test]
fn x11_is_given_the_caret_s_bottom() {
    let mut state = ImeState::default();
    let at = (Point::new(10.0, 20.0), Size::new(1.0, 18.0));
    let asked = state.requests(true, Some(at), true);
    assert_eq!(asked.area, Some((Point::new(10.0, 38.0), at.1)));
}

/// B2 of `docs/desktop-native-chat-ime.md`: X11 puts the top of the
/// input method's windows at the spot, so a spot at the caret's top put
/// them over the text row. On the box's first row and on a wrapped row
/// it scrolled to, the spot is at the painted row's bottom, on the
/// caret; elsewhere the caret's own rectangle goes.
#[test]
fn x11_s_spot_keeps_the_input_methods_windows_off_the_text_row() {
    let mut stage = native();
    typed(&mut stage, "word");
    for scrolled in [false, true] {
        if scrolled {
            typed(&mut stage, &" word".repeat(400));
        }
        preedit(&mut stage, "\u{306b}", Some(3));
        let (caret, size) = area(&mut stage);
        let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
        let (caret_row, _) = hosted.caret.expect("the caret is shown");
        assert_eq!(caret_row > 0, scrolled, "on a wrapped row: {scrolled}");
        let [x0, top, x1, bottom] = row(&stage, caret_row);
        let mut state = ImeState::default();
        let spot = state.requests(true, Some((caret, size)), true).area;
        let (spot, _) = spot.expect("told where");
        assert!(spot.y >= bottom - 0.5, "{spot:?} under {top}..{bottom}");
        assert!(spot.y <= bottom + size.height, "{spot:?} just under it");
        assert!((x0..=x1).contains(&spot.x) && (spot.x - caret.x).abs() < 0.5);
        let mut state = ImeState::default();
        let rect = state.requests(true, Some((caret, size)), false).area;
        assert_eq!(rect, Some((caret, size)), "the caret, elsewhere");
        assert!((caret.y - top).abs() < 0.5 && (size.height - (bottom - top)).abs() < 0.5);
        commit(&mut stage, "\u{306b}");
    }
}

#[test]
fn x11_is_given_the_caret_s_top_where_the_screen_is_cramped_under_it() {
    let caret = (Point::new(10.0, 20.0), Size::new(1.0, 18.0));
    let bottom = (Point::new(10.0, 38.0), caret.1);
    for (room, spot) in [
        (None, bottom),
        (Some(500.0), bottom),
        (Some(18.0 * super::super::CRAMPED_ROWS), bottom),
        (Some(52.0), bottom),
        (Some(30.0), caret),
        (Some(0.0), caret),
    ] {
        let mut state = ImeState {
            room_below: Some((caret, room)),
            ..ImeState::default()
        };
        let asked = state.requests(true, Some(caret), true).area;
        assert_eq!(asked, Some(spot), "with {room:?} under it");
        // Others place their window themselves, from the caret's own.
        let mut state = ImeState {
            room_below: Some((caret, room)),
            ..ImeState::default()
        };
        assert_eq!(state.requests(true, Some(caret), false).area, Some(caret));
    }
    // Room measured under another caret says nothing of this one.
    let elsewhere = (Point::new(10.0, 900.0), caret.1);
    let mut state = ImeState {
        room_below: Some((elsewhere, Some(0.0))),
        ..ImeState::default()
    };
    assert_eq!(state.requests(true, Some(caret), true).area, Some(bottom));
}

#[test]
fn the_window_wants_an_input_method_only_for_the_native_input() {
    let mut stage = native();
    let mut state = ImeState::default();
    let asked = state.requests(stage.shell.wants_ime(), stage.shell.ime_area(), false);
    assert_eq!(asked.allow, Some(true));
    assert!(asked.area.is_some(), "the caret of the empty input");
    // The input no longer drawn natively. An emptied chat keeps it
    // (decision 26), so the hosting is turned off, as the terminal app's.
    stage.shell.tabs.front_mut().tui.set_host_chat(false);
    stage.shell.dirty = true;
    draw(&mut stage);
    let asked = state.requests(stage.shell.wants_ime(), stage.shell.ime_area(), false);
    assert_eq!(asked.allow, Some(false));
}
