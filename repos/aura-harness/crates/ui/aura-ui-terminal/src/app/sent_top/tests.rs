use super::*;

const fn fit(content: usize, height: usize) -> ChatFit {
    ChatFit {
        content,
        height,
        reflowed: false,
        gap: 1,
    }
}

/// An app whose last frame showed `total` rows, `pad` of them blank after
/// the end, scrolled `offset` up from the end.
fn padded(total: usize, pad: usize, offset: usize) -> App {
    let mut app = App::new();
    app.chat.line_count = total;
    app.scroll_offset = offset;
    app.chat.sent = SentTop {
        hold: Hold::Off,
        pad,
        offset,
    };
    app
}

#[test]
fn with_nothing_sent_the_chat_scrolls_as_it_always_did() {
    let mut app = App::new();
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (100, 80));
    assert!(!app.chat_held());
    app.scroll_chat_rows(5);
    assert_eq!(app.fit_chat_scroll(fit(104, 20)), (104, 75), "held still");
}

#[test]
fn blank_rows_fill_as_the_chat_grows_and_then_it_follows_the_end() {
    let mut app = padded(30, 10, 0);
    assert_eq!(app.fit_chat_scroll(fit(20, 30)), (30, 0));
    assert!(app.chat_held(), "blank rows on screen");
    assert_eq!(app.fit_chat_scroll(fit(25, 30)), (30, 0), "the view still");
    assert_eq!(app.fit_chat_scroll(fit(35, 30)), (35, 5), "following");
    assert!(!app.chat_held());
}

#[test]
fn blank_rows_stay_while_the_user_scrolls_and_fill_with_the_view_still() {
    // 90 rows and 10 blank, 20 on screen at the end; the user scrolls up 3.
    let mut app = padded(100, 10, 0);
    app.scroll_chat_rows(3);
    assert_eq!(app.fit_chat_scroll(fit(90, 20)), (100, 77));
    assert_eq!(
        app.fit_chat_scroll(fit(90, 20)),
        (100, 77),
        "the blank kept"
    );
    assert!(app.chat_held(), "blank rows under the view");
    app.scroll_chat_rows(-3);
    assert_eq!(
        app.fit_chat_scroll(fit(90, 20)),
        (100, 80),
        "back down as far as it went up"
    );
    app.scroll_chat_rows(3);
    app.fit_chat_scroll(fit(90, 20));
    assert_eq!(
        app.fit_chat_scroll(fit(97, 20)),
        (100, 77),
        "filling, still"
    );
    assert_eq!(app.scroll_offset, 3, "what came in is below the view");
    assert_eq!(
        app.fit_chat_scroll(fit(104, 20)),
        (104, 77),
        "past the blank, held still as ever"
    );
    assert_eq!(app.scroll_offset, 7);
    assert!(!app.chat_held());
    app.scroll_chat_rows(-7);
    assert_eq!(
        app.fit_chat_scroll(fit(104, 20)),
        (104, 84),
        "back at the end, the last row is the view's last"
    );
}

#[test]
fn scrolled_to_the_top_and_back_the_blank_rows_are_still_there() {
    let mut app = padded(100, 10, 0);
    app.scroll_chat_to_top();
    assert_eq!(app.fit_chat_scroll(fit(90, 20)), (100, 0));
    assert_eq!(app.fit_chat_scroll(fit(90, 20)), (100, 0), "none dropped");
    app.scroll_chat_rows(-10_000);
    assert_eq!(
        app.fit_chat_scroll(fit(90, 20)),
        (100, 80),
        "back as it was"
    );
    app.scroll_chat_to_bottom();
    assert_eq!(app.fit_chat_scroll(fit(90, 20)), (90, 70), "End drops them");
    assert!(!app.chat_held());
}

#[test]
fn a_reflow_drops_the_blank_rows() {
    let mut app = padded(30, 10, 0);
    let reflowed = ChatFit {
        reflowed: true,
        ..fit(20, 30)
    };
    assert_eq!(app.fit_chat_scroll(reflowed), (20, 0));
    assert!(!app.chat_held());
}

#[test]
fn a_scroll_while_waiting_for_the_message_ends_the_hold() {
    let mut app = App::new();
    app.pin_sent_message();
    assert_eq!(app.chat.sent.hold, Hold::Waiting(None));
    app.scroll_chat_rows(3);
    app.fit_chat_scroll(fit(100, 20));
    assert_eq!(app.chat.sent.hold, Hold::Off);
}

#[test]
fn a_held_block_no_longer_shown_ends_the_hold() {
    let mut app = App::new();
    app.chat.sent.hold = Hold::On(7);
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (100, 80));
    assert_eq!(app.chat.sent.hold, Hold::Off);
    assert!(!app.chat_held());
}

#[test]
fn another_chat_on_screen_forgets_the_hold_and_its_blank_rows() {
    let mut app = padded(30, 10, 0);
    app.chat.sent.hold = Hold::On(7);
    assert_eq!(app.take_sent_pad(), 10);
    assert!(!app.chat_held());
}

#[test]
fn a_followed_reply_follows_the_end_until_the_user_scrolls() {
    let mut app = App::new();
    app.chat.sent.hold = Hold::Followed(7);
    assert_eq!(app.fit_chat_scroll(fit(100, 20)), (100, 80), "at the end");
    assert_eq!(app.fit_chat_scroll(fit(104, 20)), (104, 84), "following");
    assert!(!app.chat_held(), "the front end follows too");
    assert_eq!(app.sent_message(), Some(7), "the message is still known");
    app.scroll_chat_rows(3);
    assert_eq!(app.fit_chat_scroll(fit(104, 20)), (104, 81));
    assert_eq!(app.sent_message(), None, "the user scrolled away");
}

#[test]
fn the_next_send_starts_a_new_hold_after_a_followed_one() {
    let mut app = App::new();
    app.chat.sent.hold = Hold::Followed(7);
    app.pin_sent_message();
    assert_eq!(app.chat.sent.hold, Hold::Waiting(None));
    assert_eq!(app.sent_message(), None);
}
