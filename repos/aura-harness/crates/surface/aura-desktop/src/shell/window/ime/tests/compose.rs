//! Composing and committing: what is painted, what the App holds, and
//! which keys reach it.

use super::*;

const NIHON: &str = "\u{306b}\u{307b}\u{3093}"; // にほん
const NIPPON: &str = "\u{65e5}\u{672c}"; // 日本

#[test]
fn a_japanese_composition_in_windows_order_is_typed_once_on_commit() {
    let mut stage = native();
    ime(&mut stage, Ime::Enabled);
    let steps = [
        ("n", 1),
        ("\u{306b}", 3),
        ("\u{306b}h", 4),
        ("\u{306b}\u{307b}", 6),
        (NIHON, 9),
    ];
    for (text, cursor) in steps {
        // Windows sends each key as Process, which types nothing.
        press(&mut stage, NamedKey::Process);
        preedit(&mut stage, text, Some(cursor));
        assert_eq!(painted(&mut stage, 0), text, "replaced, not appended");
        assert_eq!(input(&stage), "", "not typed while composing");
    }
    // The conversion, its caret at its start.
    press(&mut stage, NamedKey::Process);
    preedit(&mut stage, NIPPON, Some(0));
    assert_eq!(painted(&mut stage, 0), NIPPON);
    commit(&mut stage, NIPPON);
    ime(&mut stage, Ime::Disabled);
    assert_eq!(input(&stage), NIPPON, "typed once");
    assert_eq!(painted(&mut stage, 0), NIPPON);
    let caret = stage.shell.tabs.front().tui.hosted_input().unwrap().caret;
    assert_eq!(caret, Some((0, NIPPON.len())), "after what was committed");
    assert!(sent(&mut stage).is_empty());
}

#[test]
fn a_commit_goes_in_at_the_caret() {
    let mut stage = native();
    typed(&mut stage, "ab");
    press(&mut stage, NamedKey::ArrowLeft);
    preedit(&mut stage, NIHON, Some(9));
    assert_eq!(painted(&mut stage, 0), format!("a{NIHON}b"));
    assert_eq!(input(&stage), "ab");
    commit(&mut stage, NIPPON);
    assert_eq!(input(&stage), format!("a{NIPPON}b"));
    assert_eq!(painted(&mut stage, 0), format!("a{NIPPON}b"));
    typed(&mut stage, "c");
    assert_eq!(input(&stage), format!("a{NIPPON}cb"), "the caret after it");
}

#[test]
fn a_cancelled_composition_leaves_the_input_as_it_was() {
    let mut stage = native();
    typed(&mut stage, "hi");
    preedit(&mut stage, "\u{306b}\u{307b}", Some(6));
    assert_eq!(painted(&mut stage, 0), "hi\u{306b}\u{307b}");
    // Esc is the input method's: it cancels, as Windows ends it.
    press(&mut stage, NamedKey::Escape);
    ime(&mut stage, Ime::Preedit(String::new(), None));
    ime(&mut stage, Ime::Disabled);
    assert_eq!(input(&stage), "hi");
    assert_eq!(painted(&mut stage, 0), "hi");
    assert!(sent(&mut stage).is_empty());
    typed(&mut stage, "!");
    assert_eq!(input(&stage), "hi!", "keys reach the input again");
}

#[test]
fn keys_while_composing_neither_send_nor_edit() {
    let mut stage = native();
    typed(&mut stage, "hello ");
    preedit(&mut stage, NIHON, Some(9));
    let keys = [
        NamedKey::Enter,
        NamedKey::Backspace,
        NamedKey::Delete,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::Tab,
    ];
    for key in keys {
        press(&mut stage, key);
    }
    typed(&mut stage, "x");
    assert_eq!(input(&stage), "hello ");
    assert!(sent(&mut stage).is_empty(), "Enter picked a candidate");
    assert_eq!(painted(&mut stage, 0), format!("hello {NIHON}"));

    preedit(&mut stage, NIPPON, Some(6));
    commit(&mut stage, NIPPON);
    press(&mut stage, NamedKey::Enter);
    assert_eq!(sent(&mut stage), [format!("hello {NIPPON}")]);
    assert_eq!(input(&stage), "");
}

#[test]
fn a_commit_and_the_next_preedit_together_type_the_first_only() {
    // Wayland hands both over in one batch, as Korean moves on to the
    // next syllable.
    let mut stage = native();
    preedit(&mut stage, "\u{314e}", Some(3)); // ㅎ
    preedit(&mut stage, "\u{d558}", Some(3)); // 하
    preedit(&mut stage, "\u{d55c}", Some(3)); // 한
    commit(&mut stage, "\u{d55c}");
    preedit(&mut stage, "\u{3131}", Some(3)); // ㄱ
    assert_eq!(input(&stage), "\u{d55c}");
    assert_eq!(painted(&mut stage, 0), "\u{d55c}\u{3131}");
    preedit(&mut stage, "\u{ac00}", Some(3)); // 가
    commit(&mut stage, "\u{ac00}");
    assert_eq!(input(&stage), "\u{d55c}\u{ac00}");
    assert_eq!(painted(&mut stage, 0), "\u{d55c}\u{ac00}");
}

#[test]
fn losing_the_keyboard_while_composing_does_not_keep_the_keys() {
    let mut stage = native();
    preedit(&mut stage, "\u{306b}\u{307b}", Some(6));
    stage.shell.focused(false, stage.now);
    stage.shell.focused(true, stage.now);
    typed(&mut stage, "ok");
    assert_eq!(input(&stage), "ok");
    assert_eq!(painted(&mut stage, 0), "ok", "the preedit went");
}

#[test]
fn the_input_method_switched_on_again_starts_afresh() {
    let mut stage = native();
    preedit(&mut stage, "\u{306b}", Some(3));
    ime(&mut stage, Ime::Enabled);
    typed(&mut stage, "ok");
    assert_eq!(input(&stage), "ok");
}

#[test]
fn the_input_box_going_while_composing_does_not_keep_the_keys() {
    let mut stage = native();
    preedit(&mut stage, "\u{306b}", Some(3));
    // The input no longer drawn natively. An emptied chat keeps it
    // (decision 26), so the hosting is turned off, as the terminal app's.
    stage.shell.tabs.front_mut().tui.set_host_chat(false);
    stage.shell.dirty = true;
    draw(&mut stage);
    assert!(!stage.shell.wants_ime());
    typed(&mut stage, "ok");
    assert_eq!(input(&stage), "ok");
}

#[test]
fn a_composed_commit_of_what_a_key_typed_before_is_typed() {
    let mut stage = native();
    typed(&mut stage, "a");
    preedit(&mut stage, "a", Some(1));
    commit(&mut stage, "a");
    assert_eq!(input(&stage), "aa", "composed, not the key's echo");
    // With no composing between, it is the key's echo.
    typed(&mut stage, "b");
    ime(&mut stage, Ime::Commit("b".to_string()));
    assert_eq!(input(&stage), "aab");
}

#[test]
fn a_commit_shows_the_caret_as_a_key_does() {
    let mut stage = native();
    stage.pass(std::time::Duration::from_millis(700));
    ime(&mut stage, Ime::Commit(NIPPON.to_string()));
    assert_eq!(stage.shell.blink_from, stage.now, "the blink starts over");
}
