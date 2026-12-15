use super::*;

const fn fit(content: usize, height: usize) -> ChatFit {
    ChatFit {
        content,
        height,
        reflowed: false,
        gap: 1,
    }
}

#[test]
fn the_runway_is_at_least_half_the_body() {
    assert_eq!(runway_rows(100, 20, None), 10, "no message sent");
    assert_eq!(runway_rows(100, 21, None), 10);
    assert_eq!(runway_rows(100, 20, Some(10)), 10, "a long exchange");
    assert_eq!(runway_rows(0, 20, None), 10, "an empty chat");
}

#[test]
fn the_least_runway_is_what_a_chat_with_nothing_sent_keeps() {
    for height in [0, 1, 20, 21, 69] {
        assert_eq!(least_runway(height), runway_rows(100, height, None));
    }
    assert_eq!(least_runway(20), 10);
}

#[test]
fn the_runway_grows_so_the_latest_message_reaches_the_top() {
    // The message's gap on row 90 of a chat 95 rows long, 20 on screen:
    // 15 blank rows put row 90 on the body's first at the end.
    assert_eq!(runway_rows(95, 20, Some(90)), 15);
    // A short chat: the message heads it, the rest of the body blank.
    assert_eq!(runway_rows(6, 20, Some(0)), 14);
}

#[test]
fn a_streaming_reply_fills_the_runway_with_the_length_still_then_grows_it() {
    // 20 rows on screen, the message sent on row 90: its reply fills in
    // under it and the chat's length stays 110, its first row on screen
    // 90, until the reply's end reaches half the body.
    let mut totals = Vec::new();
    for content in 93..=115 {
        totals.push(content + runway_rows(content, 20, Some(90)));
    }
    let (still, grown) = totals.split_at(8);
    assert!(still.iter().all(|total| *total == 110), "{totals:?}");
    let expected: Vec<usize> = (111..=125).collect();
    assert_eq!(grown, expected, "a row more for each row that came in");
}

#[test]
fn following_the_end_moves_on_by_only_the_rows_that_came_in() {
    let mut app = App::new();
    // 100 rows and the 10 of half the body under them, 20 on screen.
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (110, 90));
    assert_eq!(app.fit_chat_scroll(fit(104, 20)), (114, 94), "following");
    app.scroll_chat_rows(5);
    assert_eq!(app.fit_chat_scroll(fit(108, 20)), (118, 89), "held still");
    app.scroll_chat_to_bottom();
    assert_eq!(app.fit_chat_scroll(fit(108, 20)), (118, 98), "the end");
}

#[test]
fn sending_scrolls_to_the_end() {
    let mut app = App::new();
    app.fit_chat_scroll(fit(100, 20));
    app.scroll_chat_rows(30);
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (110, 60));
    app.pin_sent_message();
    assert_eq!(app.scroll_offset, 0);
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (110, 90));
}

#[test]
fn the_terminal_tab_keeps_no_runway() {
    let mut app = App::new();
    app.terminal_mode = true;
    assert_eq!(app.chat_runway(fit(100, 20)), 0);
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (100, 80));
    app.scroll_chat_rows(5);
    app.pin_sent_message();
    assert_eq!(app.scroll_offset, 5, "a command leaves the view alone");
}
