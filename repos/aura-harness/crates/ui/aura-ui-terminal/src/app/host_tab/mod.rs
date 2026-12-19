//! Where each agent runs, the footer switch that moves it, and the HOST
//! side tab: the vital facts of the host the agent on screen runs on.
//!
//! The switch sits at the right end of the footer, after the status
//! (`● Ready  💻 local`). Clicking it opens the placement menu ("Run on
//! this machine", "Run in the cloud"); picking one, `/cloud` and `/local`
//! send [`UiEvent::SetPlacement`] and show the move at once; the app
//! answers with [`crate::events::UiCommand::SetPlacement`] as the move
//! starts and again when it ends, which confirms the switch or puts it
//! back. A busy agent is not moved.

mod account;
mod menu;
#[cfg(test)]
mod menu_tests;
mod runpod;
mod switch;
#[cfg(test)]
mod tests;

pub(crate) use switch::padded_button;
pub use switch::{switch_label, switch_rect, SWITCH_GAP};

use std::collections::HashMap;

use super::scroll::InfoScroll;
use super::{contains, App, HoverTarget, NotificationType, SidePanelTab};
use crate::events::UiEvent;
use crate::host::{HostAction, HostView, PlacementState, PlacementView};
use ratatui::layout::Rect;

/// Cloud state the app keeps.
#[derive(Debug, Default)]
pub(crate) struct CloudUi {
    runpod: runpod::RunPod,
    /// Placement of every agent the app was told about, by hex id.
    placements: HashMap<String, PlacementState>,
    /// The HOST tab of the agent on screen.
    host: Option<HostView>,
    /// How far the HOST tab is scrolled.
    pub(crate) host_scroll: InfoScroll,
    /// The HOST tab's buttons in the last frame, each with its cells.
    buttons: Vec<(Rect, HostAction)>,
    /// The HOST tab's preview links in the last frame, each with its
    /// cells and URL.
    links: Vec<(Rect, String)>,
    /// The switch's button in the last frame: its cells and padding.
    switch: Option<Rect>,
    /// The last move that landed, for the sweep across its new label.
    landed: Option<switch::Landing>,
    /// Whether cloud mode is set up, from the last placement update.
    cloud_ready: bool,
}

impl App {
    fn notify(&mut self, text: &str, kind: NotificationType) {
        self.notifications.show(Some((text.to_string(), kind)));
    }

    /// Where the agent on screen runs, for the footer switch.
    #[must_use]
    pub fn placement(&self) -> PlacementState {
        self.host
            .cloud
            .placements
            .get(&self.active_agent_id)
            .cloned()
            .unwrap_or(PlacementState {
                cloud_ready: self.host.cloud.cloud_ready,
                ..PlacementState::default()
            })
    }

    /// Whether `agent_id` runs in the cloud, and whose it is there:
    /// `Some(None)` for your own, `Some(Some("alice"))` for another
    /// user's, `None` for an agent that runs here.
    #[must_use]
    pub fn cloud_owner(&self, agent_id: &str) -> Option<Option<&str>> {
        let state = self.host.cloud.placements.get(agent_id)?;
        (state.placement == PlacementView::Cloud).then_some(state.owner.as_deref())
    }

    /// Where `agent_id` runs.
    #[must_use]
    pub fn placement_of(&self, agent_id: &str) -> PlacementView {
        self.host
            .cloud
            .placements
            .get(agent_id)
            .map_or(PlacementView::Local, |state| state.placement)
    }

    /// Where `agent_id` runs, as the app last said, when it said.
    #[must_use]
    pub fn placement_state_of(&self, agent_id: &str) -> Option<&PlacementState> {
        self.host.cloud.placements.get(agent_id)
    }

    /// The HOST tab of the agent on screen, when the app sent one.
    #[must_use]
    pub fn host_view(&self) -> Option<&HostView> {
        self.host
            .cloud
            .host
            .as_ref()
            .filter(|view| view.agent_id == self.active_agent_id)
    }

    /// Keep the HOST tab's scroll inside a document `total` lines long
    /// shown `visible` lines at a time, returning the first line to show.
    pub fn sync_host_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.host.cloud.host_scroll.sync(total, visible)
    }

    /// Whether placing `agent_id` as `state` changes nothing the app
    /// shows: the state it has, cloud mode set up or not the same.
    pub(in crate::app) fn placement_unchanged(
        &self,
        agent_id: &str,
        state: &PlacementState,
    ) -> bool {
        state.cloud_ready == self.host.cloud.cloud_ready
            && self.placement_state_of(agent_id) == Some(state)
    }

    pub(super) fn cmd_set_placement(&mut self, agent_id: String, state: PlacementState) {
        self.host.cloud.cloud_ready = state.cloud_ready;
        let woke = !state.asleep && agent_id == self.active_agent_id && self.machine_asleep();
        if woke && self.sandbox.is_remote() {
            self.ticks.sandbox_stale = true;
        }
        self.note_landing(&agent_id, &state);
        self.host.cloud.placements.insert(agent_id, state);
    }

    /// Whether the agent on screen has a cloud machine that is asleep, so
    /// nothing is read from it.
    pub(crate) fn machine_asleep(&self) -> bool {
        self.host
            .cloud
            .placements
            .get(&self.active_agent_id)
            .is_some_and(|placement| placement.asleep)
    }

    pub(super) fn cmd_set_host(&mut self, view: HostView) {
        if self
            .host
            .cloud
            .host
            .as_ref()
            .is_none_or(|old| old.agent_id != view.agent_id)
        {
            self.host.cloud.host_scroll = InfoScroll::default();
        }
        self.host.cloud.host = Some(view);
    }

    /// Work a HOST button for the agent on screen.
    pub(super) fn request_host_action(&mut self, action: HostAction) {
        if action == HostAction::Flip {
            self.request_placement(self.placement().placement.flipped());
            return;
        }
        let agent_id = self.active_agent_id.clone();
        self.request_host_action_of(&agent_id, action);
    }

    /// Work a HOST button for agent `agent_id`, on screen or not, as its
    /// menu does. A flip is no button here: it moves only the agent on
    /// screen (see [`Self::request_placement`]).
    pub(in crate::app) fn request_host_action_of(&mut self, agent_id: &str, action: HostAction) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::HostAction {
                agent_id: agent_id.to_string(),
                action,
            });
        }
    }

    /// `/cloud [setup|pull|sleep|wake|destroy|replace|renew-hub|revoke-hub]`,
    /// `/cloud machines`, `/cloud destroy-machine <name>`, `/local [force]`
    /// and `/host`.
    pub(super) fn handle_cloud_command(&mut self, cmd: &str, arg: &str) {
        if cmd == "cloud" && self.account_machines_command(arg) {
            return;
        }
        match (cmd, arg) {
            ("local", "all") => self.request_host_action(HostAction::LocalAll),
            ("local", "force") => self.request_host_action(HostAction::MoveAnyway),
            ("local", _) => self.request_placement(PlacementView::Local),
            ("host" | "links", _) => self.show_side_tab(SidePanelTab::Host),
            ("cloud", "") => self.request_placement(PlacementView::Cloud),
            ("cloud", "setup") => {
                if let Some(tx) = &self.link.event_tx {
                    let _ = tx.try_send(UiEvent::CloudSetup);
                }
            }
            ("cloud", "pull") => self.request_host_action(HostAction::Pull),
            ("cloud", "sleep") => self.request_host_action(HostAction::Sleep),
            ("cloud", "wake") => self.request_host_action(HostAction::Wake),
            ("cloud", "stop-runner") => self.request_host_action(HostAction::StopRunner),
            ("cloud", "destroy") => self.request_host_action(HostAction::Destroy),
            ("cloud", "replace") => self.request_host_action(HostAction::Replace),
            ("cloud", "revoke-hub") => {
                self.notify(aura_ui::host::REVOKE_HUB_WARNING, NotificationType::Warning);
            }
            ("cloud", "revoke-hub confirm") => self.request_host_action(HostAction::RevokeHub),
            ("cloud", "renew-hub") => self.request_host_action(HostAction::RenewHubAccess),
            ("cloud", "host" | "status") => self.show_side_tab(SidePanelTab::Host),
            (_, other) => self.notify(
                &format!(
                    "Unknown /cloud option `{other}`: use setup, pull, sleep, wake, destroy, replace, stop-runner, renew-hub, revoke-hub, machines or destroy-machine <name>"
                ),
                NotificationType::Warning,
            ),
        }
    }

    /// Record where the HOST tab drew its buttons this frame, each with
    /// what it does (none while they are scrolled off).
    pub fn set_host_buttons(&mut self, buttons: Vec<(Rect, HostAction)>) {
        self.host.cloud.buttons = buttons;
    }

    /// The HOST button at a screen cell, by its place among them.
    pub(super) fn host_button_at(&self, column: u16, row: u16) -> Option<usize> {
        self.host
            .cloud
            .buttons
            .iter()
            .position(|&(area, _)| contains(Some(area), column, row))
    }

    /// Record where the HOST tab drew its preview links this frame, each
    /// with its URL (none while they are scrolled off).
    pub fn set_host_links(&mut self, links: Vec<(Rect, String)>) {
        self.host.cloud.links = links;
    }

    /// The HOST preview link at a screen cell, by its place among them.
    pub(super) fn host_link_at(&self, column: u16, row: u16) -> Option<usize> {
        self.host
            .cloud
            .links
            .iter()
            .position(|(area, _)| contains(Some(*area), column, row))
    }

    /// What the pointer lights on the HOST tab at a screen cell.
    pub(super) fn hovered_host(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.host_button_at(column, row)
            .map(HoverTarget::HostButton)
            .or_else(|| self.host_link_at(column, row).map(HoverTarget::HostLink))
    }

    /// A click on a HOST button works it; one on a preview link opens it
    /// in the browser.
    pub(super) fn click_host(&mut self, column: u16, row: u16) {
        if let Some(index) = self.host_button_at(column, row) {
            let (_, action) = self.host.cloud.buttons[index];
            self.request_host_action(action);
        } else if let Some(index) = self.host_link_at(column, row) {
            let url = self.host.cloud.links[index].1.clone();
            self.open_link(&url);
        }
    }

    /// Scroll the HOST tab by `delta` rows.
    pub(super) fn scroll_host(&mut self, delta: isize) {
        self.host.cloud.host_scroll.by(delta);
    }
}
