//! A channel member's TERMINAL tab in the desktop app: a line typed there
//! runs as the member's command, never as a message to it, for a member
//! working here and one on a cloud machine alike, and what it printed
//! shows in the terminal, not on CHAT.

use super::support::{click_on, click_under};
use super::*;
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui::host::PlacementView;
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// What `pwd` prints in the tests.
const PRINTED: &str = "/work/zode-m2";

/// `#zode`, coordinated by `m1`, open with its MEMBERS showing; `m2` on
/// a cloud machine of its own when `cloud`.
fn channel_stage(cloud: bool) -> Stage {
    let member = |id: &str| AgentSummary {
        id: id.into(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        cloud_machine: cloud && id == "m2",
        ..AgentSummary::default()
    };
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m1".into(),
        members: vec![member("m1"), member("m2")],
        placement: if cloud {
            PlacementView::Cloud
        } else {
            PlacementView::Local
        },
        ..ChannelSummary::default()
    };
    let mut stage = stage();
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    click_on(&mut stage, "zode");
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    stage.draw();
    stage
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

/// Send the session's answer to `m2`'s command.
fn finish(stage: &mut Stage) {
    let finished = [
        UiCommand::CommandFinished {
            output: format!("{PRINTED}\n"),
            exit_code: None,
        },
        UiCommand::Complete,
    ];
    stage
        .shell
        .commands(finished.map(|command| UiCommand::ForAgent {
            agent_id: "m2".into(),
            command: Box::new(command),
        }));
    stage.draw();
    stage.draw();
}

#[test]
fn a_members_terminal_runs_the_line_on_its_machine_not_as_a_message() {
    for cloud in [false, true] {
        let mut stage = channel_stage(cloud);
        click_under(&mut stage, "Agent m2");
        assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "m2");
        // The session's answer to the switch: the member's chat.
        stage.shell.commands([
            UiCommand::SetActiveAgent("m2".into()),
            UiCommand::ForAgent {
                agent_id: "m2".into(),
                command: Box::new(UiCommand::LoadConversation(Vec::new())),
            },
        ]);
        stage.draw();
        stage.asked();

        click_chat_tab(&mut stage, ChatTab::Terminal);
        stage.type_text("pwd");
        stage.key(ModifiersState::empty(), Press::of(NamedKey::Enter));
        let asked = stage.asked();
        let ran: Vec<&String> = asked.iter().filter(|e| e.contains("RunCommand")).collect();
        assert_eq!(ran.len(), 1, "cloud: {cloud}: {asked:?}");
        assert!(
            ran[0].contains("\"m2\"") && ran[0].contains("\"pwd\""),
            "{ran:?}"
        );
        assert!(
            !asked.iter().any(|event| event.contains("UserMessage")),
            "cloud: {cloud}: no message is sent: {asked:?}"
        );

        finish(&mut stage);
        assert!(
            stage.shell.shown_text().contains(PRINTED),
            "cloud: {cloud}: the terminal shows it:\n{}",
            stage.shell.shown_text()
        );
        click_chat_tab(&mut stage, ChatTab::Chat);
        stage.draw();
        assert!(
            !stage.shell.shown_text().contains(PRINTED),
            "cloud: {cloud}: CHAT does not"
        );
    }
}

/// A cloud member's terminal follows its `cd` on its machine: the prompt
/// drawn under the line names the new folder, and the line keeps the
/// prompt it was typed at.
#[test]
fn a_cloud_members_terminal_draws_the_folder_its_cd_moved_to() {
    let mut stage = channel_stage(true);
    // The assertion below checks a single prompt line, including the host.
    stage
        .shell
        .resized(crate::geom::Size::new(2200.0, 860.0), 1.0);
    stage.draw();
    click_under(&mut stage, "Agent m2");
    stage.shell.commands([
        UiCommand::SetActiveAgent("m2".into()),
        UiCommand::ForAgent {
            agent_id: "m2".into(),
            command: Box::new(UiCommand::LoadConversation(Vec::new())),
        },
        UiCommand::SetShellDir("/workspace".into()),
    ]);
    stage.draw();
    stage.asked();

    click_chat_tab(&mut stage, ChatTab::Terminal);
    stage.type_text("cd src");
    stage.key(ModifiersState::empty(), Press::of(NamedKey::Enter));
    let asked = stage.asked();
    assert!(
        asked
            .iter()
            .any(|event| event.contains("RunCommand") && event.contains("\"cd src\"")),
        "{asked:?}"
    );
    let finished = [
        UiCommand::CommandFinished {
            output: String::new(),
            exit_code: None,
        },
        UiCommand::Complete,
    ];
    stage
        .shell
        .commands([UiCommand::SetShellDir("/workspace/src".into())]);
    stage
        .shell
        .commands(finished.map(|command| UiCommand::ForAgent {
            agent_id: "m2".into(),
            command: Box::new(command),
        }));
    stage.draw();
    stage.draw();

    let shown = stage.shell.shown_text();
    assert!(shown.contains("workspace]$ cd src"), "{shown}");
    assert!(shown.contains("src]$"), "{shown}");
}
