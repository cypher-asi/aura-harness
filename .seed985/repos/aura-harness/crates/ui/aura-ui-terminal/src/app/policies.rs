//! The Kernel panel's POLICIES tab: the policy the kernel of the agent on
//! screen enforces, as a read-only document.
//!
//! The event loop sends each agent its [`PolicyView`] with
//! [`UiCommand::SetPolicies`]; it is kept in the agent's HUD, so it moves
//! with the agent's chat when another agent comes on screen. The view is
//! a snapshot: the event loop sends it again when the agent is shown, its
//! mode or approval level changes, or an "always allow" rule is added, and
//! the tab asks for it whenever it is opened.
//!
//! [`UiCommand::SetPolicies`]: crate::events::UiCommand::SetPolicies

use super::{App, RecordsTab};
use crate::events::{PolicyView, UiEvent};

impl App {
    /// The policy of the agent on screen, once the event loop sent it.
    #[must_use]
    pub fn policies(&self) -> Option<&PolicyView> {
        self.hud.policies.as_ref()
    }

    /// Ask the event loop for the policy of the agent on screen.
    pub(super) fn request_policies(&self) {
        if self.active_agent_id.is_empty() {
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::RequestPolicies(self.active_agent_id.clone()));
        }
    }

    /// Show the Kernel panel's POLICIES tab, as `/policies` does.
    /// In CHANNELS, and in BENCH but on an agent of a benchmark, this only
    /// says so (see [`Self::show_inbox`]).
    pub(super) fn show_policies(&mut self) {
        if self.agent_panels_hidden() {
            self.notify_no_agent_panels();
            return;
        }
        self.reveal_column_panel(crate::app::side_column::ColumnPanel::Records);
        self.panels.side_expanded = false;
        if self.records.tab == RecordsTab::Policies {
            // Already open: still bring the snapshot up to date.
            self.request_policies();
        }
        self.show_records_tab(RecordsTab::Policies);
    }

    /// Scroll the POLICIES tab by `delta` lines, as the wheel does. The
    /// renderer keeps the scroll inside the document.
    pub(super) fn scroll_policies(&mut self, delta: isize) {
        self.side.policies_scroll.by(delta);
    }

    /// Keep the POLICIES tab's scroll inside a document `total` lines long
    /// shown `visible` lines at a time, returning the first line to show.
    pub fn sync_policies_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.side.policies_scroll.sync(total, visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{AgentSummary, UiCommand};
    use crate::mode_command::PermissionMode;
    use tokio::sync::mpsc;

    fn app_with_agents() -> (App, mpsc::Receiver<UiEvent>) {
        let (tx, rx) = mpsc::channel(16);
        let mut app = App::new().with_event_sender(tx);
        let agent = |id: &str| AgentSummary {
            id: id.into(),
            name: id.to_uppercase(),
            ..AgentSummary::default()
        };
        app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        (app, rx)
    }

    fn policy_requests(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<String> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                UiEvent::RequestPolicies(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn opening_the_tab_asks_for_the_policy_of_the_agent_on_screen() {
        let (mut app, mut rx) = app_with_agents();
        app.show_records_tab(RecordsTab::Members);
        assert!(policy_requests(&mut rx).is_empty(), "MEMBERS asks nothing");
        app.show_records_tab(RecordsTab::Policies);
        assert_eq!(policy_requests(&mut rx), ["aa"]);
        app.show_records_tab(RecordsTab::Policies);
        assert!(policy_requests(&mut rx).is_empty(), "already open");
    }

    #[test]
    fn the_policies_command_shows_the_tab_and_refreshes_it() {
        let (mut app, mut rx) = app_with_agents();
        app.handle_command("/kernel");
        assert!(!app.record_panel_visible());
        app.handle_command("/policies");
        assert!(app.record_panel_visible());
        assert_eq!(app.records_tab(), RecordsTab::Policies);
        assert_eq!(policy_requests(&mut rx), ["aa"]);
        app.handle_command("/perms");
        assert_eq!(policy_requests(&mut rx), ["aa"], "asked again");
    }

    #[test]
    fn each_agent_keeps_the_policy_sent_for_it() {
        let (mut app, _rx) = app_with_agents();
        assert!(app.policies().is_none());
        app.process_command(UiCommand::ForAgent {
            agent_id: "bb".into(),
            command: Box::new(UiCommand::SetPolicies(PolicyView {
                mode: PermissionMode::Plan,
                ..PolicyView::default()
            })),
        });
        assert!(app.policies().is_none(), "sent for the agent off screen");
        app.process_command(UiCommand::SetActiveAgent("bb".into()));
        assert_eq!(app.policies().map(|p| p.mode), Some(PermissionMode::Plan));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        assert!(app.policies().is_none());
    }

    #[test]
    fn the_scroll_stays_inside_the_document() {
        let (mut app, _rx) = app_with_agents();
        app.show_records_tab(RecordsTab::Policies);
        app.scroll_policies(11);
        assert_eq!(app.sync_policies_scroll(30, 10), 11);
        app.scroll_policies(50);
        assert_eq!(app.sync_policies_scroll(30, 10), 20);
        app.scroll_policies(-30);
        assert_eq!(app.sync_policies_scroll(30, 10), 0);
        assert_eq!(app.sync_policies_scroll(5, 10), 0, "a short document");
    }
}
