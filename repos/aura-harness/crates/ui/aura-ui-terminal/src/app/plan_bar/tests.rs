//! The plan bar and the chat bar's PLAN button.

use super::*;
use crate::app::AgentsTab;
use crate::events::UiCommand;

fn plan(name: &str) -> UiCommand {
    UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/a.plan.md".to_string(),
        name: name.to_string(),
        ..PlanView::default()
    }))
}

#[test]
fn the_bar_shows_a_named_plan_of_the_agent_on_screen_only() {
    let mut app = App::new();
    assert!(app.plan_bar_plan().is_none(), "no plan");
    app.process_command(plan("Auth"));
    assert_eq!(app.plan_bar_plan().map(|p| p.name.as_str()), Some("Auth"));
    app.process_command(plan(" "));
    assert!(app.plan_bar_plan().is_none(), "a plan with no name");
    app.process_command(plan("Auth"));
    app.set_agents_tab(AgentsTab::Integrations);
    assert!(app.no_agent_on_screen());
    assert!(app.plan_bar_plan().is_none(), "no agent on screen");
}

#[test]
fn the_header_offers_any_plan_with_a_path_of_the_agent_on_screen() {
    let mut app = App::new();
    assert_eq!(app.header_plan(), None, "no plan");
    app.process_command(plan(" "));
    assert_eq!(
        app.header_plan(),
        Some(".aura/plans/a.plan.md"),
        "a plan with no name still has a button"
    );
    app.process_command(UiCommand::SetPlan(Some(PlanView::default())));
    assert_eq!(app.header_plan(), None, "a plan with no path");
    app.process_command(plan("Auth"));
    app.set_agents_tab(AgentsTab::Integrations);
    assert_eq!(app.header_plan(), None, "no agent on screen");
}

#[test]
fn the_chat_bars_plan_button_opens_the_plan_over_the_chat() {
    use crate::app::{DetailView, Pane};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".aura/plans")).unwrap();
    std::fs::write(
        dir.path().join(".aura/plans/a.plan.md"),
        "---\nname: Auth\ntodos: []\n---\n\n# Auth\n",
    )
    .unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    app.open_pane_plan(Pane::Chat);
    assert!(app.detail_view().is_none(), "no plan, nothing opens");

    app.process_command(plan("Auth"));
    app.open_pane_plan(Pane::Side);
    assert!(app.detail_view().is_none(), "only the chat's bar has one");
    app.open_pane_plan(Pane::Chat);
    assert!(matches!(app.detail_view(), Some(DetailView::Plan(_))));
}

#[test]
fn the_bar_put_away_ends_its_hover() {
    let mut app = App::new();
    let area = Rect::new(0, 5, 20, 2);
    app.set_plan_bar_row(Some((area, "p".to_string())));
    assert!(!app.plan_bar_mouse(MouseEventKind::Moved, 3, 6));
    assert!(app.plan_bar_hovered());
    app.set_plan_bar_row(None);
    assert!(!app.plan_bar_hovered());
    assert!(
        !app.plan_bar_mouse(MouseEventKind::Down(MouseButton::Left), 3, 6),
        "nothing drawn, nothing to press"
    );
}
