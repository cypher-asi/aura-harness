//! Cancelling a composition as ibus over XIM (X11) does: Escape is the
//! input method's, which says nothing, and winit, still composing, hands
//! every later key over as a commit of its text (`docs/desktop-native-
//! chat-ime.md`, B1).

use super::*;
use crate::shell::ime::CANCEL_GRACE;
use std::time::Duration;
use winit::keyboard::{KeyCode, PhysicalKey};

const KANA: &str = "\u{304b}\u{306a}"; // かな
const NIHON: &str = "\u{306b}\u{307b}\u{3093}"; // にほん

/// The window's side on X11, where the input method takes a spot only.
fn x11() -> ImeState {
    ImeState {
        spot_only: Some(true),
        ..ImeState::default()
    }
}

/// Escape heard raw by `state`'s window, as the input method takes it.
fn raw_escape(stage: &mut Stage, state: &ImeState) {
    let escape = PhysicalKey::Code(KeyCode::Escape);
    state.raw_key(&mut stage.shell, escape, stage.now);
}

/// Time passes by `by` and the shell catches up, as the window's loop
/// wakes it.
fn wait(stage: &mut Stage, by: Duration) {
    stage.now += by;
    stage.shell.advance(stage.now);
}

/// Enter while winit still thinks the input method composes: the
/// preedit cleared, then its text committed.
fn stuck_enter(stage: &mut Stage) {
    commit(stage, "\r");
}

#[test]
fn an_unanswered_escape_on_x11_ends_the_composition_shown() {
    let mut stage = native();
    typed(&mut stage, "hi");
    ime(&mut stage, Ime::Enabled);
    preedit(&mut stage, "\u{304b}", Some(3));
    preedit(&mut stage, KANA, Some(6));
    assert_eq!(painted(&mut stage, 0), format!("hi{KANA}"));
    let state = x11();
    raw_escape(&mut stage, &state);
    assert!(
        stage.shell.deadline(stage.now) <= stage.now + CANCEL_GRACE,
        "the loop wakes for it"
    );
    // Within the grace the input method may still answer.
    wait(&mut stage, CANCEL_GRACE / 2);
    assert_eq!(painted(&mut stage, 0), format!("hi{KANA}"));
    wait(&mut stage, CANCEL_GRACE);
    assert_eq!(painted(&mut stage, 0), "hi", "the old text is gone");
    assert_eq!(input(&stage), "hi");
    assert!(sent(&mut stage).is_empty());

    // Enter then sends what was there before.
    stuck_enter(&mut stage);
    assert_eq!(sent(&mut stage), vec!["hi".to_string()]);
    assert_eq!(input(&stage), "");
}

#[test]
fn keys_after_an_unanswered_escape_reach_the_input() {
    let mut stage = native();
    preedit(&mut stage, KANA, Some(6));
    let state = x11();
    raw_escape(&mut stage, &state);
    wait(&mut stage, CANCEL_GRACE * 2);
    // winit, still composing, commits each key's text.
    commit(&mut stage, "a");
    commit(&mut stage, "b");
    assert_eq!(input(&stage), "ab");
    assert_eq!(painted(&mut stage, 0), "ab");
}

#[test]
fn an_answer_after_escape_keeps_the_composition() {
    let mut stage = native();
    preedit(&mut stage, "\u{65e5}\u{672c}", Some(0));
    let state = x11();
    // Mozc steps back from the conversion to the reading.
    raw_escape(&mut stage, &state);
    preedit(&mut stage, NIHON, Some(9));
    wait(&mut stage, CANCEL_GRACE * 2);
    assert_eq!(painted(&mut stage, 0), NIHON, "still composing");
    // fcitx5 ends it itself.
    raw_escape(&mut stage, &state);
    ime(&mut stage, Ime::Preedit(String::new(), None));
    assert!(stage.shell.ime_cancel_due().is_none(), "nothing waits");
    wait(&mut stage, CANCEL_GRACE * 2);
    assert_eq!(input(&stage), "");
    commit(&mut stage, NIHON);
    assert_eq!(input(&stage), NIHON);
}

#[test]
fn a_raw_escape_elsewhere_than_x11_does_nothing() {
    for spot_only in [None, Some(false)] {
        let mut stage = native();
        preedit(&mut stage, KANA, Some(6));
        let state = ImeState {
            spot_only,
            ..ImeState::default()
        };
        raw_escape(&mut stage, &state);
        wait(&mut stage, CANCEL_GRACE * 2);
        assert_eq!(painted(&mut stage, 0), KANA, "with {spot_only:?}");
    }
}

#[test]
fn a_raw_escape_with_nothing_composed_waits_for_nothing() {
    let mut stage = native();
    typed(&mut stage, "hi");
    raw_escape(&mut stage, &x11());
    assert!(stage.shell.ime_cancel_due().is_none());
    preedit(&mut stage, KANA, Some(6));
    wait(&mut stage, CANCEL_GRACE * 2);
    assert_eq!(painted(&mut stage, 0), format!("hi{KANA}"));
}

#[test]
fn committed_control_characters_act_as_their_keys() {
    let mut stage = native();
    commit(&mut stage, "abc");
    commit(&mut stage, "\u{8}");
    assert_eq!(input(&stage), "ab", "Backspace");
    press(&mut stage, NamedKey::ArrowLeft);
    commit(&mut stage, "\u{7f}");
    assert_eq!(input(&stage), "a", "Delete");
    stage.shell.modifiers_changed(ModifiersState::SHIFT);
    commit(&mut stage, "\r");
    stage.shell.modifiers_changed(ModifiersState::empty());
    assert_eq!(input(&stage), "a\n", "Shift+Enter: a new line");
    commit(&mut stage, "b\u{7}");
    assert_eq!(input(&stage), "a\nb", "other control characters dropped");
    assert!(sent(&mut stage).is_empty());
    commit(&mut stage, "\n");
    assert_eq!(sent(&mut stage), vec!["a\nb".to_string()], "Enter sends");
}
