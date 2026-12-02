use super::channels::channels_app;
use super::*;

/// [`channels_app`] with a live event channel, so agents come on screen,
/// `#zode`'s coordinator on it and its worker coded `WK7`.
fn channels_app_with_events() -> (
    crate::App,
    tokio::sync::mpsc::Receiver<crate::events::UiEvent>,
) {
    use crate::app::{AgentsTab, PaneTab};
    use crate::events::UiCommand;
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let mut app = crate::App::new().with_event_sender(tx);
    let mut channels = channels_app().channels().to_vec();
    channels[0].members[1].code = Some("WK7".to_string());
    app.process_command(UiCommand::SetChannels(channels));
    app.unfold_channel_members();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    assert_eq!(app.active_agent_id(), "co");
    (app, rx)
}

#[test]
fn test_a_member_chat_is_named_in_the_chat_bar_and_its_close_button_goes_back() {
    use crate::app::HoverTarget;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mouse = |kind, column: u16, row: u16| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    };
    let (mut app, _rx) = channels_app_with_events();
    let rows = render_rows(&mut app, 140);
    // The worker's status row, which hits the worker as its first does.
    let (row, column) = rows
        .iter()
        .enumerate()
        .skip_while(|(_, text)| !text.contains("WK7"))
        .find_map(|(y, text)| text.find("Idle").map(|x| (y, text[..x].chars().count())))
        .unwrap_or_else(|| panic!("no member row in:\n{}", rows.join("\n")));
    let at = |n: usize| u16::try_from(n).unwrap();
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        at(column),
        at(row),
    ));
    assert_eq!(app.active_agent_id(), "wk");

    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    let bar = rows
        .iter()
        .position(|text| text.contains("WK7 · subagent · #zode"))
        .unwrap_or_else(|| panic!("no member bar in:\n{screen}"));
    assert!(rows[bar].contains("WORKER"), "{:?}", rows[bar]);
    assert!(rows[bar].contains("TERMINAL"), "{:?}", rows[bar]);
    assert!(rows[bar].contains('✕'), "{:?}", rows[bar]);
    assert!(screen.contains("Message WK7"), "{screen}");
    let column = rows[bar].find("TERMINAL").unwrap();
    let column = rows[bar][..column].chars().count();
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        at(column),
        at(bar),
    ));
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Terminal);

    let close = app.areas.detail_close.expect("the close button");
    app.handle_mouse(mouse(MouseEventKind::Moved, close.x, close.y));
    assert_eq!(app.hover(), Some(HoverTarget::CloseDetail));
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        close.x,
        close.y,
    ));
    assert_eq!(app.active_agent_id(), "co");
    assert!(app.channel_open());
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    assert!(!screen.contains("WK7 · subagent"), "{screen}");
    assert!(rows[bar].contains("Zode release"), "{:?}", rows[bar]);
    assert!(!rows[bar].contains('✕'), "{:?}", rows[bar]);
}

/// The chat's bar as the hosting front end gets it to draw.
fn chat_bar(app: &crate::App) -> crate::app::PaneChrome {
    app.pane_chrome()
        .iter()
        .find(|chrome| chrome.pane == crate::app::Pane::Chat)
        .cloned()
        .expect("the chat's bar")
}

#[test]
fn test_a_hosted_member_chat_bar_is_closable() {
    use crate::app::{Pane, PaneTab, SidePanelTab};
    let (mut app, _rx) = channels_app_with_events();
    app.set_host_chrome(true);
    render_rows(&mut app, 140);
    assert!(!chat_bar(&app).closable);

    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    click_worker_row(&mut app);
    assert_eq!(app.active_agent_id(), "wk");
    render_rows(&mut app, 140);
    let bar = chat_bar(&app);
    assert!(bar.closable);
    assert_eq!(bar.title.as_deref(), Some("WORKER"));
    assert_eq!(bar.info.as_deref(), Some("WK7 · subagent · #zode"));
    assert!(bar
        .tabs
        .contains(&crate::app::PaneTab::Chat(crate::app::ChatTab::Terminal)));

    app.close_pane_view(Pane::Chat);
    assert_eq!(app.active_agent_id(), "co");
    render_rows(&mut app, 140);
    let bar = chat_bar(&app);
    assert!(!bar.closable);
    assert_eq!(bar.title.as_deref(), Some("#ZODE"));
}

/// Click the worker's row on the side panel's MEMBERS tab, which names
/// it by its role.
fn click_worker_row(app: &mut crate::App) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let rows = render_rows(app, 140);
    let side = usize::from(app.areas.sandbox.expect("the side panel").x);
    let (x, y) = rows
        .iter()
        .enumerate()
        .find_map(|(y, row)| {
            let tail: String = row.chars().skip(side).collect();
            tail.contains("subagent")
                .then(|| (side + char_column(&tail, "subagent"), y))
        })
        .unwrap_or_else(|| panic!("no worker row in:\n{}", rows.join("\n")));
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
}

/// [`channels_app_with_events`] with the worker's chat opened by a click
/// on its MEMBERS row, and the receiver that keeps the session's end
/// open.
fn worker_chat_app() -> (
    crate::App,
    tokio::sync::mpsc::Receiver<crate::events::UiEvent>,
) {
    use crate::app::{PaneTab, SidePanelTab};
    let (mut app, rx) = channels_app_with_events();
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    click_worker_row(&mut app);
    assert_eq!(app.active_agent_id(), "wk");
    (app, rx)
}

/// Draw `app`, check the chat bar names the worker and ends in its close
/// button, and click that button.
fn click_the_member_chat_close_button(app: &mut crate::App) {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let rows = render_rows(app, 140);
    let bar = rows
        .iter()
        .find(|text| text.contains("WK7 · subagent · #zode"))
        .unwrap_or_else(|| panic!("no member bar in:\n{}", rows.join("\n")));
    assert!(bar.contains('✕'), "{bar:?}");
    let close = app.areas.detail_close.expect("the close button");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: close.x,
        row: close.y,
        modifiers: KeyModifiers::empty(),
    });
}

/// The chat's bar over a member's chat keeps the faint edge every
/// panel's bar has.
#[test]
fn test_a_member_chat_bar_stays_faint() {
    let colors = test_theme().colors;
    let (mut app, _rx) = worker_chat_app();
    let buffer = render_buffer(&mut app, 140);
    let row = row_of(&buffer, "WK7 · subagent · #zode");
    let border = (0..buffer.area.width)
        .rev()
        .find(|&column| buffer[(column, row)].symbol() == "│")
        .expect("the bar's right edge");
    assert_eq!(buffer[(border, row)].style().fg, Some(colors.faint));
}

#[test]
fn test_a_member_chat_with_the_channel_panel_hidden_keeps_its_close_button() {
    let (mut app, _rx) = worker_chat_app();
    app.toggle_side_column();

    click_the_member_chat_close_button(&mut app);
    assert_eq!(app.active_agent_id(), "co");
    assert!(app.channel_open());
    assert!(!app.sandbox_panel_visible(), "the panel stays hidden");
    let rows = render_rows(&mut app, 140);
    assert_eq!(app.areas.sandbox, None, "{}", rows.join("\n"));
}

#[test]
fn test_an_expanded_member_chat_keeps_its_close_button_and_stays_expanded() {
    let (mut app, _rx) = worker_chat_app();
    app.toggle_chat_expanded();
    click_the_member_chat_close_button(&mut app);
    assert_eq!(app.active_agent_id(), "co");
    assert!(app.channel_open());
    assert!(
        app.chat_expanded(),
        "the channel's chat comes back expanded"
    );
    let rows = render_rows(&mut app, 140);
    assert!(
        rows.iter().any(|row| row.contains("Zode release")),
        "{}",
        rows.join("\n")
    );
}
