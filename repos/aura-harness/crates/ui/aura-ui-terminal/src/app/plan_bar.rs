//! The plan bar under the Chat body: the plan the agent on screen works
//! to, on one shared row above the to-do drawer, the benchmark panel and
//! the queued messages, whether or not any of those show.
//!
//! The bar shows while the agent on screen has a plan with a name
//! ([`App::active_plan`]); it does not depend on the to-dos or the queue.
//! A left press on it opens the plan over the chat. A pointer move over
//! it lights it and is never used up, so the rest of the screen still
//! sees where the pointer went.
//!
//! The chat's title bar, where the front end draws it, has a PLAN button
//! for the same plan ([`App::header_plan`]), named or not.

use super::App;
use crate::events::PlanView;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Rect;

/// Where the plan bar was drawn, and whether the pointer is on it.
#[derive(Debug, Default)]
pub(crate) struct PlanBar {
    /// The bar's rows in the last frame, with the plan's path
    row: Option<(Rect, String)>,
    /// Whether the pointer is on the bar
    hovered: bool,
}

impl App {
    /// The plan the bar shows: the active plan, when an agent is on
    /// screen and the plan has a name.
    #[must_use]
    pub(crate) fn plan_bar_plan(&self) -> Option<&PlanView> {
        if self.no_agent_on_screen() {
            return None;
        }
        self.active_plan()
            .filter(|plan| !plan.name.trim().is_empty())
    }

    /// The path of the plan the chat bar's PLAN button opens: the active
    /// plan's, when an agent is on screen, named or not.
    #[must_use]
    pub(crate) fn header_plan(&self) -> Option<&str> {
        if self.no_agent_on_screen() {
            return None;
        }
        self.active_plan()
            .map(|plan| plan.path.as_str())
            .filter(|path| !path.trim().is_empty())
    }

    /// Open the plan of [`Self::header_plan`] over the chat, as the PLAN
    /// button does; nothing without one.
    pub(crate) fn open_agent_plan(&mut self) {
        let Some(path) = self.header_plan().map(str::to_string) else {
            return;
        };
        self.clear_selection();
        self.open_plan_at(&path, None);
    }

    /// Record where the bar went this frame, with the plan's path; `None`
    /// when it was not drawn, which also ends a hover over it.
    pub(crate) fn set_plan_bar_row(&mut self, row: Option<(Rect, String)>) {
        if row.is_none() {
            self.plan_bar.hovered = false;
        }
        self.plan_bar.row = row;
    }

    /// Whether the pointer is on the bar.
    #[must_use]
    pub(crate) const fn plan_bar_hovered(&self) -> bool {
        self.plan_bar.hovered
    }

    /// Pointer state that changes how the bar looks, so a move that
    /// leaves it as it was skips a redraw.
    pub(super) const fn plan_bar_pointer_state(&self) -> bool {
        self.plan_bar.hovered
    }

    /// Forget the pointer over the bar, as when a modal opened over it.
    pub(super) fn drop_plan_bar_hover(&mut self) {
        self.plan_bar.hovered = false;
    }

    /// Take a mouse event aimed at the bar. Returns whether the bar used
    /// it: a left press on it, which opens the plan. A move or a release
    /// only lights it or puts it out.
    pub(super) fn plan_bar_mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        let area = self.plan_bar.row.as_ref().map(|(area, _)| *area);
        let on_bar = super::contains(area, column, row);
        match kind {
            MouseEventKind::Down(MouseButton::Left) if on_bar => {
                let Some((_, path)) = self.plan_bar.row.clone() else {
                    return false;
                };
                self.clear_selection();
                self.open_plan_at(&path, None);
                true
            }
            MouseEventKind::Moved | MouseEventKind::Up(_) => {
                self.plan_bar.hovered = on_bar;
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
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
}
