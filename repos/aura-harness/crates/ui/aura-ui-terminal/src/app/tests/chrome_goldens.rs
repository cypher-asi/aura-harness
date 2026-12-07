//! Cell goldens of the panel chrome: whole screens with the bars, their
//! tabs and accent (at rest and mid-swipe, in each tab style), the body
//! frames with borders on and off, hosted bodies, a scrollbar, the plan
//! bar and the review bar. Recorded on the chrome drawn cell by cell,
//! before batch 4b of the zui migration (`repos/zui/docs/design.md`),
//! so the chrome drawn through zui must give the same cells.
//!
//! A blank cell's foreground colour shows nowhere, so it is left out of
//! the comparison: the old chrome styled the blank cells of a border
//! with no lines, the chrome on zui leaves them be.
//!
//! A missing golden is written; `AURA_UPDATE_GOLDENS=1` writes them all
//! again.

use super::*;
use crate::app::{ChatTab, SidePanelTab};
use crate::events::{
    AgentSummary, ChannelCommand, PlanReviewView, PlanView, QueuedItemView, TodoState, TodoView,
};
pub(super) use crate::golden_tests::check_in;
use crate::{BorderPanel, PanelBorders, TabStyle, Theme};
use ratatui::buffer::Buffer;
use std::time::{Duration, Instant};

const WIDTH: u16 = 140;
const HEIGHT: u16 = 44;

/// The screen `app` draws in `theme`, `width` columns wide.
fn draw(app: &mut App, theme: &Theme, width: u16) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(width, HEIGHT);
    let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
    terminal
        .draw(|frame| crate::render(frame, app, theme))
        .expect("drawn");
    terminal.backend().buffer().clone()
}

/// Compare `buf` with the chrome's golden `name`.
fn check(name: &str, buf: &Buffer) {
    check_in("chrome", name, buf);
}

fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        proof: None,
        ready: false,
    }
}

/// An agent on screen with a named plan, an open to-do list, two queued
/// messages and enough agents that their list scrolls.
fn busy_app() -> App {
    let mut app = App::new();
    let agents: Vec<AgentSummary> = (0..40)
        .map(|i| AgentSummary {
            id: format!("a{i}"),
            name: format!("Agent {i}"),
            ..AgentSummary::default()
        })
        .collect();
    app.process_command(UiCommand::SetAgents(agents));
    app.process_command(UiCommand::SetActiveAgent("a0".to_string()));
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/auth.plan.md".to_string(),
        name: "Auth".to_string(),
        ..PlanView::default()
    })));
    app.process_command(UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    let queued = |id, text: &str| QueuedItemView {
        id,
        text: text.to_string(),
        editable: true,
        urgent: false,
    };
    app.process_command(UiCommand::SetQueue(vec![
        queued(1, "first"),
        queued(2, "second"),
    ]));
    app
}

/// The themes and tab styles every screen is drawn in.
fn themes() -> Vec<(&'static str, Theme)> {
    let mut out = vec![("cyber", Theme::cyber()), ("day", Theme::day())];
    for (name, style) in [
        ("bottom", TabStyle::Bottom),
        ("borderless", TabStyle::Borderless),
    ] {
        out.push((name, Theme::cyber().with_tab_style(style)));
    }
    out.push((
        "borders_off",
        Theme::cyber().with_borders(PanelBorders::all(false)),
    ));
    out.push((
        "chat_borders_off",
        Theme::cyber().with_borders(PanelBorders::all(true).with(BorderPanel::Main, false)),
    ));
    out
}

#[test]
fn the_chrome_at_rest_in_every_theme_and_tab_style() {
    for (name, theme) in themes() {
        let mut app = busy_app();
        check(&format!("rest_{name}"), &draw(&mut app, &theme, WIDTH));
        let mut app = busy_app();
        check(&format!("narrow_{name}"), &draw(&mut app, &theme, 72));
    }
}

#[test]
fn the_accent_mid_swipe_in_every_tab_style() {
    for (name, theme) in themes() {
        let t0 = Instant::now();
        let mut app = busy_app();
        app.set_frame_time(Some(t0));
        draw(&mut app, &theme, WIDTH);
        app.show_chat_tab(ChatTab::Graph);
        app.show_side_tab(SidePanelTab::Repo);
        draw(&mut app, &theme, WIDTH);
        app.set_frame_time(Some(t0 + Duration::from_millis(40)));
        check(&format!("swipe_{name}"), &draw(&mut app, &theme, WIDTH));
    }
}

#[test]
fn hosted_bars_and_bodies() {
    for (name, theme) in themes() {
        let mut app = busy_app();
        app.set_host_chrome(true);
        check(&format!("hosted_{name}"), &draw(&mut app, &theme, WIDTH));
    }
}

#[test]
fn the_review_bar() {
    let mut mismatches = Vec::new();
    for (name, theme) in themes() {
        let (_dir, mut app) = app_in_channel("co");
        app.process_command(UiCommand::Channel(ChannelCommand::PlanReviews {
            channel_id: "c1".to_string(),
            reviews: vec![PlanReviewView {
                member: "re".to_string(),
                code: "RE36".to_string(),
                subject: "Login".to_string(),
                path: ".aura/plans/login.plan.md".to_string(),
                name: "Login form".to_string(),
                text: "# Login form\n".to_string(),
                revising: false,
                at_ms: 1,
            }],
        }));
        let buf = draw(&mut app, &theme, WIDTH);
        let result = std::panic::catch_unwind(|| check(&format!("review_{name}"), &buf));
        if result.is_err() {
            mismatches.push(name);
        }
    }
    assert!(mismatches.is_empty(), "changed themes: {mismatches:?}");
}
