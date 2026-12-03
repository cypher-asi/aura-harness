//! A row of a channel's to-do drawer on the desktop puts the member doing
//! it on screen, as its MEMBERS row does, with the conversation on the
//! grid or painted natively; the drawer's `Show less` opens no agent.

use super::support::{cell_of, click_on, more_label};
use super::*;

/// `#zode` open, coordinated by the seeded `a1`, with the member `RE37`
/// (`re37`), and the coordinator's eight to-dos, the first given to
/// `RE37`; the conversation painted natively when `native`.
fn channel_with_todos(native: bool) -> Stage {
    use aura_ui::events::{AgentSummary, ChannelSummary, TodoState, TodoView};
    use aura_ui_terminal::AgentsTab;

    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer {code}"),
        code: Some(code.into()),
        definition: Some("rust-engineer".into()),
        ..AgentSummary::default()
    };
    let todos = (0..8)
        .map(|i| TodoView {
            content: format!("Chore {i} "),
            state: if i == 0 {
                TodoState::InProgress
            } else {
                TodoState::Pending
            },
            assignee: (i == 0).then(|| "RE37".to_string()),
            task: None,
            proof: None,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members: vec![member("a1", "CO1"), member("re37", "RE37")],
            ..ChannelSummary::default()
        }])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.set_host_chat(native);
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage
}

fn on_screen(stage: &Stage) -> &str {
    stage.shell.tabs.front().tui.active_agent_id()
}

#[test]
fn a_todo_row_puts_its_member_on_screen_and_show_less_does_not() {
    for native in [false, true] {
        let mut stage = channel_with_todos(native);
        assert_eq!(on_screen(&stage), "a1", "native {native}");

        let more = more_label(&stage).expect("+N more in the header");
        click_on(&mut stage, &more);
        assert!(cell_of(&stage, "Show less").is_some(), "native {native}");
        click_on(&mut stage, "Show less");
        assert!(cell_of(&stage, "Show less").is_none(), "native {native}");
        assert_eq!(on_screen(&stage), "a1", "native {native}: no agent");

        click_on(&mut stage, "Chore 0 ");
        assert_eq!(on_screen(&stage), "re37", "native {native}: its member");
        let asked = stage.asked();
        assert!(
            asked.iter().any(|event| event.contains("\"re37\"")),
            "native {native}: {asked:?}"
        );
    }
}
