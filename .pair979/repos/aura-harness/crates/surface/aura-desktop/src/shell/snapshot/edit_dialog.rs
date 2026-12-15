//! The edit-channel dialog in the window stays open, and on screen, with
//! what was typed in it, while the channel it edits keeps busy: the
//! session's commands reach the tab and the window draws frame after
//! frame under it.

use super::fixtures::seed;
use crate::router::testing::{cell_of, click, screen};
use crate::shell::keys::Press;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    AgentSummary, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary,
    MergeEntryView, MergeQueueView, MessageData, MessageRole, UiCommand,
};
use aura_ui_terminal::{AgentsTab, AppState, PaneTab};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
use winit::keyboard::NamedKey;

const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);

fn member(id: &str, name: &str, running: bool) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: name.into(),
        running,
        ..AgentSummary::default()
    }
}

/// `#zode`, coordinated by `co`, with `members` and `title`.
fn zode(members: Vec<AgentSummary>, title: &str) -> UiCommand {
    UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: title.into(),
        coordinator_id: "co".into(),
        members,
        ..ChannelSummary::default()
    }])
}

fn post(seq: u64, text: &str) -> UiCommand {
    UiCommand::Channel(ChannelCommand::Post {
        channel_id: "c1".into(),
        post: ChannelPostView {
            seq,
            author: ChannelPostAuthor::User,
            text: text.into(),
            at_ms: 1_704_200_000_000 + seq * 1000,
            ..ChannelPostView::default()
        },
    })
}

fn queue(entries: usize) -> UiCommand {
    UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: (0..entries)
                .map(|n| MergeEntryView {
                    id: format!("q{n}"),
                    branch: format!("aura/merge-{n:02}"),
                    queued_at: "2024-01-02T10:00:00Z".into(),
                    ..MergeEntryView::default()
                })
                .collect(),
            ..MergeQueueView::default()
        },
    })
}

fn said(agent: &str, text: &str) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            text,
        ))),
    }
}

/// What an active channel sends, a batch at a time.
fn busy_channel() -> Vec<Vec<UiCommand>> {
    let lead = || member("co", "CO1: Lead", true);
    vec![
        vec![zode(vec![lead(), member("m1", "RUS1: Parser", true)], "")],
        vec![post(1, "@RUS1 take the parser"), queue(1)],
        vec![UiCommand::SetActiveAgent("co".into()), said("co", "on it")],
        vec![said("m1", "parser done"), queue(3)],
        vec![UiCommand::SetActiveAgent("m1".into())],
        vec![UiCommand::SetActiveAgent("co".into())],
        vec![UiCommand::ShowWarning("q1 failed its checks".into())],
        vec![
            zode(vec![lead()], "renamed by someone else"),
            post(2, "shipped"),
        ],
        vec![queue(0)],
    ]
}

/// Open `#zode`'s "Edit channel" from its row's menu in the tab in front.
fn open_edit_form(h: &mut Stage) {
    let tui = &mut h.shell.tabs.front_mut().tui;
    tui.select_pane_tab(CHANNELS);
    let rows = screen(tui);
    let at = rows
        .iter()
        .enumerate()
        .skip(2)
        .find_map(|(y, row)| row.find("zode").map(|x| (row[..x].chars().count(), y)))
        .unwrap_or_else(|| panic!("no #zode row:\n{}", rows.join("\n")));
    let at = (
        u16::try_from(at.0).expect("on screen"),
        u16::try_from(at.1).expect("on screen"),
    );
    click(tui, MouseButton::Right, at);
    let rows = screen(tui);
    click(tui, MouseButton::Left, cell_of(&rows, "Edit channel"));
    assert_eq!(tui.state(), AppState::Form, "the form opened");
}

#[test]
fn the_edit_channel_dialog_stays_open_and_on_screen_while_the_channel_is_busy() {
    let mut h = stage();
    seed(&mut h);
    h.apply([zode(vec![member("co", "CO1: Lead", false)], "Zode release")]);
    open_edit_form(&mut h);
    h.type_text(" 2");
    h.shell.key_pressed(&Press::of(NamedKey::ArrowLeft), h.now);
    h.shell.frame(h.now);
    assert!(
        h.shell.text().contains("Zode release 2"),
        "{}",
        h.shell.text()
    );

    for batch in busy_channel() {
        h.apply(batch);
        h.pass(std::time::Duration::from_millis(250));
        h.shell.frame(h.now);
        let tui = &h.shell.tabs.front().tui;
        assert_eq!(tui.state(), AppState::Form, "still open");
        let shown = h.shell.text();
        assert!(shown.contains(" EDIT #zode "), "still on screen:\n{shown}");
        assert!(shown.contains("Zode release 2"), "text kept:\n{shown}");
    }

    // The cursor is where it was left, and Esc still closes it.
    h.type_text("x");
    h.shell.frame(h.now);
    assert!(
        h.shell.text().contains("Zode release x2"),
        "{}",
        h.shell.text()
    );
    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    h.shell.tabs.front_mut().tui.handle_key(esc);
    assert!(h.shell.tabs.front().tui.modal().is_none());
}
