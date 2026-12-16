//! The chat bar's end over an agent, as the hosting front end gets it:
//! held back until the agent's plan is known, then fading in with the
//! info it had, so the front end draws it where it stays.

use super::channel_member_chat::{channels_app_with_events, click_worker_row};
use super::*;
use crate::app::{BarEnd, Pane, PaneChrome, PaneTab, SidePanelTab};
use crate::events::{PlanView, UiCommand};

/// The chat's bar as the hosting front end gets it to draw.
fn chat_bar(app: &crate::App) -> PaneChrome {
    app.pane_chrome()
        .iter()
        .find(|chrome| chrome.pane == Pane::Chat)
        .cloned()
        .expect("the chat's bar")
}

#[test]
fn a_members_bar_end_waits_for_its_plan_then_fades_in_with_its_info() {
    let (mut app, _rx) = channels_app_with_events();
    app.set_host_chrome(true);
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    click_worker_row(&mut app);
    assert_eq!(app.active_agent_id(), "wk");
    render_rows(&mut app, 140);
    let waiting = chat_bar(&app);
    assert_eq!(waiting.end, BarEnd::Hidden, "the plan is not known yet");
    assert!(!waiting.plan);

    app.process_command(UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/a.plan.md".to_string(),
        ..PlanView::default()
    })));
    render_rows(&mut app, 140);
    let known = chat_bar(&app);
    assert!(
        matches!(known.end, BarEnd::Fading(_) | BarEnd::Shown),
        "{:?}",
        known.end
    );
    assert!(known.plan, "with its PLAN button");
    assert_eq!(known.info, waiting.info, "the same info, laid out alike");
    assert_eq!(known.title, waiting.title);
}
