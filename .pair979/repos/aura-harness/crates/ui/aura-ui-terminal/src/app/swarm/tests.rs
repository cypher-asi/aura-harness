//! The SWARM tab in the app: shown for an open channel only, in the tab
//! cycle after TERMINAL; its rows open each agent's chat, fold, scroll
//! and follow the channel as it changes.

use super::rows::SwarmRow;
use super::tree::tests::{channel, entry};
use crate::app::{AgentsTab, App, ChatTab, PaneTab};
use crate::events::{ChannelCommand, MergeQueueView, MergeStateView, UiCommand, UiEvent};
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::Terminal;
use tokio::sync::mpsc;

/// The app with channel `c1` open on its coordinator `co`, its queue
/// testing `r1`'s branch.
pub(crate) fn channel_app() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(vec![channel()]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: vec![entry("q1", "r1", MergeStateView::Running)],
            ..MergeQueueView::default()
        },
    }));
    assert!(app.channel_open());
    app
}

pub(crate) fn draw(app: &mut App) {
    draw_at(app, 40);
}

/// Draw `app` on a screen `height` rows tall.
fn draw_at(app: &mut App, height: u16) {
    let theme = crate::Theme::cyber();
    let mut terminal = Terminal::new(TestBackend::new(140, height)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
}

/// `channel_app` on SWARM, drawn, sending its events to the receiver.
fn on_swarm() -> (App, mpsc::Receiver<UiEvent>) {
    let mut app = channel_app();
    let (tx, rx) = mpsc::channel(64);
    app.link.event_tx = Some(tx);
    app.show_chat_tab(ChatTab::Swarm);
    draw(&mut app);
    (app, rx)
}

/// Where row `want` of SWARM was drawn last frame.
fn drawn(app: &App, want: impl Fn(SwarmRow) -> bool) -> Rect {
    let swarm = app.swarm();
    swarm
        .drawn
        .iter()
        .find(|(_, at)| swarm.rows.get(*at).copied().is_some_and(&want))
        .map(|(area, _)| *area)
        .expect("the row is drawn")
}

fn node_row(app: &App, id: &str) -> Rect {
    let at = app.swarm().tree().nodes.iter().position(|n| n.id == id);
    drawn(app, |row| Some(row) == at.map(SwarmRow::Node))
}

/// The agent the events waiting in `rx` last asked to put on screen.
fn switch_request(rx: &mut mpsc::Receiver<UiEvent>) -> Option<String> {
    let mut last = None;
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::FocusAgent(id) | UiEvent::SelectAgent(id) = event {
            last = Some(id);
        }
    }
    last
}

#[test]
fn swarm_is_a_channel_tab_after_terminal_and_never_a_projects() {
    assert!(!ChatTab::ALL.contains(&ChatTab::Swarm));
    let mut app = App::new();
    app.show_chat_tab(ChatTab::Swarm);
    assert_eq!(app.chat_tab(), ChatTab::Chat, "no channel open");

    let mut app = channel_app();
    let tabs: Vec<ChatTab> = app
        .chat_tab_layout(120)
        .cells
        .iter()
        .map(|cell| cell.tab)
        .collect();
    assert_eq!(tabs, [ChatTab::Chat, ChatTab::Terminal, ChatTab::Swarm]);
    app.shift_chat_tab(true);
    app.shift_chat_tab(true);
    assert_eq!(app.chat_tab(), ChatTab::Swarm);
    assert!(app.swarm().is_open());
    app.shift_chat_tab(true);
    assert_eq!(app.chat_tab(), ChatTab::Chat, "round to CHAT");
    assert!(!app.swarm().is_open());
}

#[test]
fn clicking_a_members_row_opens_its_chat_and_the_channels_row_the_channel() {
    let (mut app, mut rx) = on_swarm();
    let r1 = node_row(&app, "r1");
    assert!(app.click_swarm(r1.x + 20, r1.y + 1), "its second row too");
    assert_eq!(switch_request(&mut rx).as_deref(), Some("r1"));
    assert_eq!(app.chat_tab(), ChatTab::Chat, "its chat shows");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("r1"));

    let (mut app, mut rx) = on_swarm();
    let channel = drawn(&app, |row| row == SwarmRow::Channel);
    assert!(app.click_swarm(channel.x + 20, channel.y));
    assert_eq!(
        switch_request(&mut rx),
        None,
        "the coordinator is on screen"
    );
    assert_eq!(app.chat_tab(), ChatTab::Chat, "the channel's chat");
    assert!(app.member_chat().is_none());
}

#[test]
fn the_chevron_folds_a_node_and_the_fold_rows_open() {
    let (mut app, _rx) = on_swarm();
    let rows = app.swarm().rows().len();
    let le = node_row(&app, "le");
    // The lead is a level in: its icon after one level of guides.
    let lead = crate::components::ROW_INSET + crate::animation::AURA_WIDTH + 2;
    let icon = le.x + u16::try_from(lead).unwrap();
    let was = app.member_chat().is_none();
    assert!(app.click_swarm(icon, le.y));
    assert!(app.swarm().is_folded("le"));
    assert_eq!(app.swarm().rows().len(), rows - 3, "r1, s1 and 1 finished");
    assert_eq!(app.member_chat().is_none(), was, "no chat opened");
    assert!(app.click_swarm(icon, le.y));
    assert!(!app.swarm().is_folded("le"));

    draw(&mut app);
    let finished = drawn(&app, |row| matches!(row, SwarmRow::Finished { .. }));
    assert!(app.click_swarm(finished.x + 20, finished.y));
    assert!(app.swarm().rows().contains(&SwarmRow::Node(4)));
    draw(&mut app);
    let archived = drawn(&app, |row| matches!(row, SwarmRow::ArchivedHeading { .. }));
    assert!(app.click_swarm(archived.x + 20, archived.y));
    assert!(app.swarm().archived_open());
}

#[test]
fn the_wheel_scrolls_rows_and_a_new_channel_list_shows_at_once() {
    let (mut app, _rx) = on_swarm();
    app.scroll_down(2);
    draw_at(&mut app, 16);
    assert_eq!(app.swarm().first, 2);
    app.scroll_up(10);
    assert_eq!(app.swarm().first, 0);

    let mut changed = channel();
    changed.members[5].waiting_for_sign_in = false;
    changed.members[5].running = true;
    app.process_command(UiCommand::SetChannels(vec![changed]));
    draw(&mut app);
    let r3 = app.swarm().tree().nodes.iter().find(|n| n.id == "r3");
    assert_eq!(r3.map(|n| n.state), Some(super::tree::NodeState::Working));
}

#[test]
fn a_merge_under_test_on_screen_asks_to_be_drawn_again() {
    let (mut app, _rx) = on_swarm();
    assert!(app.swarm().due.is_some(), "r1's merge is testing");
    app.show_chat_tab(ChatTab::Chat);
    assert!(app.swarm().due.is_none());
    assert!(!app.take_swarm_due());
}

#[test]
fn page_down_scrolls_the_tree_while_the_input_is_minimized() {
    use crossterm::event::{KeyCode, KeyEvent};
    let (mut app, _rx) = on_swarm();
    draw_at(&mut app, 16);
    assert_eq!(app.swarm().first, 0);
    app.handle_key(KeyEvent::from(KeyCode::PageDown));
    draw_at(&mut app, 16);
    assert_eq!(app.chat_tab(), ChatTab::Swarm, "the box stays away");
    assert!(app.swarm().first > 0, "the tree scrolled");
}

#[test]
fn leaving_the_channel_closes_swarm() {
    let mut app = channel_app();
    app.show_chat_tab(ChatTab::Swarm);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Projects));
    assert_ne!(app.chat_tab(), ChatTab::Swarm);
}
