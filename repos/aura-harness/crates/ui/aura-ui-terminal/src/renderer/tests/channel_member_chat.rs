use super::channels::channels_app;
use super::*;

/// [`channels_app`] with a live event channel, so agents come on screen,
/// `#zode`'s coordinator on it and its worker coded `WK7`.
pub(super) fn channels_app_with_events() -> (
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

/// A left click on cell (`column`, `row`) of `app`'s screen.
fn click(app: &mut crate::App, column: usize, row: usize) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let at = (u16::try_from(column).unwrap(), u16::try_from(row).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn test_a_member_chat_is_named_in_the_chat_bar_and_its_close_button_goes_back() {
    use crate::app::HoverTarget;
    use crossterm::event::MouseEventKind;
    let (mut app, _rx) = channels_app_with_events();
    let rows = render_rows(&mut app, 140);
    // The worker's status row, which hits the worker as its first does.
    let (row, column) = rows
        .iter()
        .enumerate()
        .skip_while(|(_, text)| !text.contains("WK7"))
        .find_map(|(y, text)| text.find("Idle").map(|x| (y, text[..x].chars().count())))
        .unwrap_or_else(|| panic!("no member row in:\n{}", rows.join("\n")));
    click(&mut app, column, row);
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
    click(&mut app, char_column(&rows[bar], "TERMINAL"), bar);
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Terminal);

    let close = app.areas.detail_close.expect("the close button");
    mouse_at(&mut app, MouseEventKind::Moved, (close.x, close.y));
    assert_eq!(app.hover(), Some(HoverTarget::CloseDetail));
    click(&mut app, usize::from(close.x), usize::from(close.y));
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
    assert_eq!(
        bar.info.as_deref(),
        Some("WK7 · subagent"),
        "the desktop's bar names no channel"
    );
    assert_eq!(bar.title_style, crate::app::TitleStyle::AgentHeader);
    assert!(bar
        .tabs
        .contains(&crate::app::PaneTab::Chat(crate::app::ChatTab::Terminal)));

    app.close_pane_view(Pane::Chat);
    assert_eq!(app.active_agent_id(), "co");
    render_rows(&mut app, 140);
    let bar = chat_bar(&app);
    assert!(!bar.closable);
    assert_eq!(bar.title, None, "no #channel tag before the tabs");
}

/// Click the worker's row on the side panel's MEMBERS tab, which names
/// it by its role: its second row, under that name, since a click on the
/// name opens its card instead.
pub(super) fn click_worker_row(app: &mut crate::App) {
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
    click(app, x, y + 1);
}

/// [`channels_app_with_events`] with the worker's chat opened by a click
/// on its MEMBERS row, and the receiver that keeps the session's end
/// open.
pub(super) fn worker_chat_app() -> (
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
    let rows = render_rows(app, 140);
    let bar = rows
        .iter()
        .find(|text| text.contains("WK7 · subagent · #zode"))
        .unwrap_or_else(|| panic!("no member bar in:\n{}", rows.join("\n")));
    assert!(bar.contains('✕'), "{bar:?}");
    let close = app.areas.detail_close.expect("the close button");
    click(app, usize::from(close.x), usize::from(close.y));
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
    app.settle_side_slide();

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

/// The desktop's bar over a member's chat gets a PLAN button once the
/// member has a plan, and over the channel's chat it ends in that button
/// rather than the channel's name.
#[test]
fn test_hosted_chat_bars_name_no_channel_and_offer_the_plan() {
    use crate::app::TitleStyle;
    use crate::events::{PlanView, UiCommand};
    let (mut app, _rx) = channels_app_with_events();
    app.set_host_chrome(true);
    render_rows(&mut app, 140);
    let bar = chat_bar(&app);
    assert_eq!(bar.info, None, "no Zode release before the expand box");
    assert_eq!(bar.title_style, TitleStyle::Boxed);
    assert!(!bar.plan);

    app.select_pane_tab(crate::app::PaneTab::Side(
        crate::app::SidePanelTab::ChannelMembers,
    ));
    click_worker_row(&mut app);
    render_rows(&mut app, 140);
    assert!(!chat_bar(&app).plan, "no plan yet");
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/w.plan.md".to_string(),
        ..PlanView::default()
    })));
    render_rows(&mut app, 140);
    let bar = chat_bar(&app);
    assert!(bar.plan, "a plan gets the button while the chat is open");
    assert_eq!(bar.title_style, TitleStyle::AgentHeader);
}

/// Put the chat on Claude Sonnet 4.6, served by a Claude Max plan.
fn on_a_claude_max_plan(app: &mut crate::App) {
    use crate::events::{ModelOptionView, UiCommand};
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "claude/claude-sonnet-4-6".to_string(),
            label: "Claude Sonnet 4.6".to_string(),
            local: false,
            installed: true,
            group: "Claude plan".to_string(),
            provider: Some("claude".to_string()),
            available: true,
            context_window: None,
        }],
        current: "claude/claude-sonnet-4-6".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: vec!["Claude Max 20x".to_string()],
        thinking: Some("high".to_string()),
    });
}

/// The status line under the input, and that the header row has none of
/// it, on whatever chat `app` shows.
fn assert_cm_in_the_status_line_only(app: &mut crate::App, view: &str) {
    let rows = render_rows(app, 140);
    let footer = rows.last().expect("a status line");
    assert!(
        footer.contains("Sonnet 4.6 · high · CM"),
        "{view}: {footer:?}"
    );
    for gone in ["CM", "Sonnet", "●"] {
        assert!(!rows[0].contains(gone), "{view}: {gone} in {:?}", rows[0]);
    }
}

#[test]
fn test_the_channel_chat_and_a_member_chat_show_cm_in_the_status_line() {
    let (mut app, _rx) = channels_app_with_events();
    on_a_claude_max_plan(&mut app);
    assert!(app.channel_open());
    assert_cm_in_the_status_line_only(&mut app, "the channel's chat");

    let (mut app, _rx) = worker_chat_app();
    on_a_claude_max_plan(&mut app);
    assert!(
        app.member_chat().is_some(),
        "the worker's chat is on screen"
    );
    assert_cm_in_the_status_line_only(&mut app, "a member's chat");
}
