use super::*;
use crossterm::event::KeyEvent;
use std::time::Instant;

#[test]
fn test_key_result() {
    let result = KeyResult::continue_running();
    assert!(!result.should_quit());

    let result = KeyResult::quit();
    assert!(result.should_quit());
}

#[test]
fn kitty_control_letters_map_back_to_their_legacy_keys() {
    let ctrl = KeyModifiers::CONTROL;
    let cases = [
        (
            (KeyCode::Char('['), ctrl),
            (KeyCode::Esc, KeyModifiers::NONE),
        ),
        (
            (KeyCode::Char('m'), ctrl),
            (KeyCode::Enter, KeyModifiers::NONE),
        ),
        (
            (KeyCode::Char('i'), ctrl),
            (KeyCode::Tab, KeyModifiers::NONE),
        ),
        // Anything else, or with more than Control held, is left alone.
        ((KeyCode::Char('j'), ctrl), (KeyCode::Char('j'), ctrl)),
        (
            (KeyCode::Char('m'), ctrl | KeyModifiers::SHIFT),
            (KeyCode::Char('m'), ctrl | KeyModifiers::SHIFT),
        ),
        (
            (KeyCode::Char('i'), ctrl | KeyModifiers::ALT),
            (KeyCode::Char('i'), ctrl | KeyModifiers::ALT),
        ),
        (
            (KeyCode::Char('m'), KeyModifiers::NONE),
            (KeyCode::Char('m'), KeyModifiers::NONE),
        ),
        ((KeyCode::Esc, ctrl), (KeyCode::Esc, ctrl)),
    ];
    for ((code, modifiers), (want_code, want_modifiers)) in cases {
        let key = legacy_control_key(KeyEvent::new(code, modifiers));
        assert_eq!(
            (key.code, key.modifiers),
            (want_code, want_modifiers),
            "{code:?} {modifiers:?}"
        );
        assert_eq!(key.kind, KeyEventKind::Press);
    }
}

#[test]
fn frames_come_every_16_ms_and_space_out_when_they_take_long() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    let pace = |took| frames::Pace {
        ticked: now,
        drawn: Some(now),
        took,
        min_frame: frames::Pacing::default().min_frame,
    };
    assert_eq!(pace(ms(1)).next_frame(), now + ms(16));
    assert_eq!(pace(ms(20)).next_frame(), now + ms(40));
    let capped = frames::Pace {
        min_frame: ms(50),
        ..pace(ms(1))
    };
    assert_eq!(
        capped.next_frame(),
        now + ms(50),
        "no sooner than the least given"
    );
    assert_eq!(
        frames::Pace {
            took: ms(30),
            ..capped
        }
        .next_frame(),
        now + ms(60)
    );
    assert_eq!(
        pace(ms(1)).next_tick(),
        now + ms(50),
        "animations keep their pace"
    );
    let first = frames::Pace {
        drawn: None,
        ..pace(ms(1))
    };
    assert!(
        first.next_frame() <= Instant::now(),
        "the first frame is due at once"
    );
}
