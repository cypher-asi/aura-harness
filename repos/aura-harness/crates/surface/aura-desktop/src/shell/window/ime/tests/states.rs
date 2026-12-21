//! The first message of a chat composed through an input method, in
//! every state with no conversation on screen yet, and the TERMINAL
//! tab's prompt (decision 26 of `docs/desktop-native-chat.md`): each
//! hands its input over, so it takes an input method as a
//! conversation's input does.

use super::*;
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui_terminal::{AgentsTab, ChatTab, PaneTab};

const NIHON: &str = "\u{306b}\u{307b}\u{3093}"; // にほん
const NIPPON: &str = "\u{65e5}\u{672c}"; // 日本

/// `stage` with the chat hosted, drawn twice; no conversation shows and
/// the input takes an input method.
fn hosted(mut stage: Stage) -> Stage {
    stage.shell.tabs.front_mut().tui.set_host_chat(true);
    draw(&mut stage);
    draw(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.chat_view().is_none(), "no conversation on screen");
    assert!(stage.shell.wants_ime(), "the input is drawn natively");
    stage
}

/// A chat with an agent and no messages yet.
fn empty() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    hosted(stage)
}

/// CHANNELS with `#zode`, which opens on its coordinator's chat at
/// once, waiting for its history.
fn channel() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let member = |id: &str, name: &str| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        ..AgentSummary::default()
    };
    let channel = ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        title: "Zode release".to_string(),
        description: "Ship it".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![member("co", "Coordinator"), member("wk", "Worker")],
        ..ChannelSummary::default()
    };
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage
}

/// A chat waiting for its agent's history: the channel's coordinator.
fn loading() -> Stage {
    let stage = channel();
    assert!(stage.shell.tabs.front().tui.chat_loading());
    hosted(stage)
}

/// An empty channel's welcome, once its coordinator's empty history came.
fn welcome() -> Stage {
    let mut stage = channel();
    stage.shell.commands([
        UiCommand::SetActiveAgent("co".to_string()),
        UiCommand::ForAgent {
            agent_id: "co".to_string(),
            command: Box::new(UiCommand::LoadConversation(Vec::new())),
        },
    ]);
    assert!(!stage.shell.tabs.front().tui.chat_loading());
    let stage = hosted(stage);
    let text = stage.shell.text();
    assert!(text.contains("Welcome to #zode"), "{text}");
    stage
}

/// The TERMINAL tab, its prompt inline in the chat panel's body.
fn terminal() -> Stage {
    let mut stage = stage();
    // Keep the entire prompt and preedit on one row even with long VM hostnames.
    stage
        .shell
        .resized(crate::geom::Size::new(2200.0, 860.0), 1.0);
    stage.seed(false);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
    assert_eq!(tui.chat_tab(), ChatTab::Terminal);
    hosted(stage)
}

/// The row of the input the caret is on, and its text as painted.
fn caret_row(stage: &mut Stage) -> (usize, String) {
    draw(stage);
    let caret = stage.shell.tabs.front().tui.hosted_input().unwrap().caret;
    let (index, _) = caret.expect("a caret");
    (index, painted(stage, index))
}

#[test]
fn the_first_message_is_composed_and_sent_as_later_ones_are() {
    for (name, state) in [
        ("no messages", empty as fn() -> Stage),
        ("loading", loading),
        ("welcome", welcome),
    ] {
        let mut stage = state();
        ime(&mut stage, Ime::Enabled);
        for (text, cursor) in [("n", 1), ("\u{306b}", 3), (NIHON, 9)] {
            // Windows sends each key as Process, which types nothing.
            press(&mut stage, NamedKey::Process);
            preedit(&mut stage, text, Some(cursor));
            assert_eq!(painted(&mut stage, 0), text, "{name}");
            assert_eq!(input(&stage), "", "{name}: not typed while composing");
        }
        let (at, frame) = (area(&mut stage), row(&stage, 0));
        assert!(inside(frame, at.0), "{name}: {at:?} outside {frame:?}");
        press(&mut stage, NamedKey::Process);
        preedit(&mut stage, NIPPON, Some(0));
        commit(&mut stage, NIPPON);
        ime(&mut stage, Ime::Disabled);
        assert_eq!(input(&stage), NIPPON, "{name}: typed once");
        assert_eq!(painted(&mut stage, 0), NIPPON, "{name}");
        assert!(
            sent(&mut stage).is_empty(),
            "{name}: the commit sends nothing"
        );
        press(&mut stage, NamedKey::Enter);
        assert_eq!(sent(&mut stage), vec![NIPPON.to_string()], "{name}");
        assert_eq!(input(&stage), "", "{name}");
    }
}

#[test]
fn the_terminal_prompt_composes_too() {
    let mut stage = terminal();
    typed(&mut stage, "echo ");
    preedit(&mut stage, NIHON, Some(9));
    let (index, text) = caret_row(&mut stage);
    assert!(text.ends_with(&format!("echo {NIHON}")), "{text:?}");
    assert_eq!(input(&stage), "echo ", "not typed while composing");
    let (at, frame) = (area(&mut stage), row(&stage, index));
    assert!(inside(frame, at.0), "{at:?} outside {frame:?}");
    commit(&mut stage, NIPPON);
    assert_eq!(input(&stage), format!("echo {NIPPON}"), "typed once");
    let (_, text) = caret_row(&mut stage);
    assert!(text.ends_with(&format!("echo {NIPPON}")), "{text:?}");
    assert!(sent(&mut stage).is_empty());
}

/// Backspace at an empty terminal prompt, from a key or an input
/// method's `\u{8}`, deletes nothing and keeps TERMINAL: only Esc and
/// the tabs go back to CHAT.
#[test]
fn backspace_on_an_empty_terminal_prompt_stays_in_the_terminal() {
    let mut stage = terminal();
    typed(&mut stage, "l");
    press(&mut stage, NamedKey::Backspace);
    assert_eq!(input(&stage), "");
    press(&mut stage, NamedKey::Backspace);
    commit(&mut stage, "\u{8}");
    draw(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.chat_tab(), ChatTab::Terminal, "Backspace stays");
    assert_eq!(input(&stage), "");

    press(&mut stage, NamedKey::Escape);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), ChatTab::Chat);
}

/// Pixels wide `text` is painted at row 0 of the input, typed into
/// `stage`, and a cell's width.
fn typed_width(mut stage: Stage, text: &str) -> (f32, f32) {
    typed(&mut stage, text);
    assert_eq!(painted(&mut stage, 0), text);
    let input = stage.shell.painter.chat().input();
    let width = input.widest_text() - row(&stage, 0)[0];
    (width, stage.shell.metrics.cell.width)
}

/// Typed at the terminal's prompt, text is set in the terminal's face:
/// a character to a cell, as the prompt and the output around it are.
/// In the chat's box it is prose, which is not.
#[test]
fn the_terminal_prompt_sets_typed_text_on_the_terminals_cells() {
    const COMMAND: &str = "ls -la";
    let (width, cell) = typed_width(terminal(), COMMAND);
    #[allow(clippy::cast_precision_loss)]
    let cells = cell * COMMAND.len() as f32;
    assert!((width - cells).abs() <= 1.0, "{width} px, not {cells}");
    let (prose, _) = typed_width(empty(), COMMAND);
    assert!(
        (prose - cells).abs() > 1.0,
        "the chat's box is prose: {prose}"
    );
}

#[test]
fn a_composition_cancelled_in_an_empty_chat_leaves_nothing() {
    let mut stage = empty();
    typed(&mut stage, "hi");
    preedit(&mut stage, "\u{306b}\u{307b}", Some(6));
    assert_eq!(painted(&mut stage, 0), "hi\u{306b}\u{307b}");
    // Esc is the input method's: it cancels, as Windows ends it.
    press(&mut stage, NamedKey::Escape);
    ime(&mut stage, Ime::Preedit(String::new(), None));
    assert_eq!(input(&stage), "hi");
    assert_eq!(painted(&mut stage, 0), "hi");
    let shaded = stage.shell.painter.chat().input().row_composing(0);
    assert_eq!(shaded, None, "no shading left");
    typed(&mut stage, "!");
    assert_eq!(input(&stage), "hi!", "keys reach the input again");
}

#[test]
fn an_input_no_longer_drawn_natively_leaves_no_caret_for_the_input_method() {
    let mut stage = empty();
    typed(&mut stage, "hi");
    assert!(area(&mut stage).1.height > 0.0, "a caret painted");
    stage.shell.tabs.front_mut().tui.set_host_chat(false);
    stage.shell.dirty = true;
    draw(&mut stage);
    assert!(!stage.shell.wants_ime());
    assert_eq!(stage.shell.ime_area(), None, "not where it was frames ago");
    assert_eq!(stage.shell.painter.chat().input().rows(), 0);
}
