//! The SWARM tab in the app: shown for an open channel only, in the tab
//! cycle after TERMINAL, and its canvas reached through the hosted
//! canvas calls when a front end draws it.

use super::model::tests::{channel, entry, queue};
use crate::app::{AgentsTab, App, ChatTab, PaneTab};
use crate::events::{ChannelCommand, MergeStateView, UiCommand};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

/// The app with channel `c1` open: its coordinator, two workers, three
/// archived members and a queue with one merge running.
pub(crate) fn channel_app() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(vec![channel(2, 3)]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: queue(vec![entry("q1", "A0", MergeStateView::Running)]),
    }));
    assert!(app.channel_open());
    app
}

pub(crate) fn draw(app: &mut App, theme: &crate::Theme) {
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, theme))
        .unwrap();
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
    app.shift_chat_tab(false);
    assert_eq!(app.chat_tab(), ChatTab::Swarm, "and back");
}

#[test]
fn a_hosted_swarm_is_left_blank_for_the_front_end_and_pans_and_zooms() {
    let theme = crate::Theme::cyber();
    let mut app = channel_app();
    app.set_host_canvas(true);
    app.show_chat_tab(ChatTab::Swarm);
    draw(&mut app, &theme);
    let canvas = app.hosted_canvas().expect("the front end draws the swarm");
    assert_eq!(Some(canvas.area), app.swarm_canvas());
    assert_eq!(canvas.clip, [canvas.area], "nothing over it");
    assert_eq!(canvas.pan.1, 0.0, "the view starts at main, on top");

    let pan = canvas.pan;
    app.pan_canvas(2.0, 1.0);
    assert_eq!(app.swarm().viewport().pan(), (pan.0 + 2.0, pan.1 + 1.0));
    app.zoom_canvas(2.0, Some((0.0, 0.0)));
    assert_eq!(app.swarm().viewport().zoom(), 2.0);
    assert!(
        app.flow().viewport().hosted_area().is_none(),
        "not the graph's"
    );
}

#[test]
fn leaving_the_channel_closes_swarm() {
    let mut app = channel_app();
    app.show_chat_tab(ChatTab::Swarm);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Projects));
    assert_ne!(app.chat_tab(), ChatTab::Swarm);
}

#[test]
fn a_merge_landing_keeps_frames_coming_until_its_slot_is_on_main() {
    use std::time::{Duration, Instant};
    let theme = crate::Theme::cyber();
    let t0 = Instant::now();
    let mut app = channel_app();
    app.set_frame_time(Some(t0));
    app.set_host_canvas(true);
    app.show_chat_tab(ChatTab::Swarm);
    draw(&mut app, &theme);
    assert!(!app.swarm_animating(), "nothing moves on opening");

    let t1 = t0 + Duration::from_secs(1);
    app.set_frame_time(Some(t1));
    let mut merged = entry("q1", "A0", MergeStateView::Merged);
    merged.merged = Some("9f8e7d6".into());
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: queue(vec![merged]),
    }));
    draw(&mut app, &theme);
    assert!(app.swarm_animating(), "q1 is on its way to main");
    app.set_frame_time(Some(t1 + aura_ui::design::FOLD));
    draw(&mut app, &theme);
    assert!(!app.swarm_animating(), "landed");

    // Off SWARM, nothing keeps frames coming.
    app.set_frame_time(Some(t1));
    app.show_chat_tab(ChatTab::Chat);
    assert!(!app.swarm_animating());
}
