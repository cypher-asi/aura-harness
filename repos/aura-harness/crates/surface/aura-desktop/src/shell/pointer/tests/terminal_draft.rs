//! The chat's input and the TERMINAL prompt are independent: a message
//! typed on CHAT never shows at the prompt after a click on TERMINAL, a
//! command typed there never shows on CHAT, and each comes back with its
//! tab (`aura_ui_terminal`'s `chat_drafts`).

use super::*;

fn input(stage: &Stage) -> String {
    stage.shell.tabs.front().tui.input().to_string()
}

/// Click the chat panel's `tab` in its header bar.
fn click_chat_tab(stage: &mut Stage, tab: ChatTab) {
    stage.draw();
    let spot = stage
        .shell
        .chrome
        .spot(PaneTab::Chat(tab))
        .expect("the tab is drawn");
    stage.drag(spot, spot);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), tab);
}

#[test]
fn chat_and_terminal_keep_their_own_drafts_across_tab_clicks() {
    let mut stage = stage();
    stage.seed(false);
    stage.type_text("a message for the agent");
    assert_eq!(input(&stage), "a message for the agent");

    click_chat_tab(&mut stage, ChatTab::Terminal);
    assert_eq!(input(&stage), "", "the message stays on CHAT");
    stage.type_text("cargo test");
    assert!(stage.shell.tabs.front().tui.input_is_command());

    click_chat_tab(&mut stage, ChatTab::Chat);
    assert_eq!(input(&stage), "a message for the agent");
    stage.draw();
    assert!(!stage.shell.text().contains("cargo test"));

    click_chat_tab(&mut stage, ChatTab::Terminal);
    assert_eq!(
        input(&stage),
        "cargo test",
        "the command stays at the prompt"
    );
}
