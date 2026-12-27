//! The footer's placement switch: its label and button, a click and the
//! pointer on it, and the sweep across its label when a move lands.

use super::App;
use crate::animation::shimmer_pass_frames;
use crate::app::{contains, HoverTarget, NotificationType};
use crate::events::UiEvent;
use crate::host::{PlacementState, PlacementView};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

/// Columns kept between the status and the switch.
pub const SWITCH_GAP: u16 = 2;

/// Columns either side of a footer button's text that light with it
/// under the pointer and take its clicks. For the switch, the left one
/// is from the gap before it and the right one from the gap before the
/// context ring, or the footer's edge inset; for the ring, the left one
/// is from that gap and the right one from the edge inset.
const BUTTON_PAD: u16 = 1;

/// A move that landed on the other placement.
#[derive(Debug)]
pub(super) struct Landing {
    /// The agent moved, by hex id
    agent_id: String,
    /// The animation frame it landed on
    frame: usize,
    /// Frames the sweep across its new label takes
    frames: usize,
}

/// Who placed a cloud agent, when it is not the user signed in here.
pub(super) fn foreign_owner(state: &PlacementState) -> Option<&str> {
    state
        .owner
        .as_deref()
        .filter(|_| state.placement == PlacementView::Cloud)
}

/// The switch's text for `state`, its mark an icon the front end draws
/// when it draws icons itself (`hosted`).
#[must_use]
pub fn switch_label(state: &PlacementState, hosted: bool) -> String {
    if let Some(moving) = &state.moving {
        return format!("◐ {moving}");
    }
    if let Some(owner) = foreign_owner(state) {
        return format!("{} {owner}", PlacementView::Cloud.mark(hosted));
    }
    let mut label = format!(
        "{} {}",
        state.placement.mark(hosted),
        state.placement.label()
    );
    if let Some(machine) = state
        .machine_state
        .as_deref()
        .filter(|_| state.placement == PlacementView::Cloud)
    {
        if machine != "ready" {
            label.push_str(" · ");
            label.push_str(machine);
        }
    }
    label
}

/// Where the switch goes in the footer `row`: its right end.
#[must_use]
pub fn switch_rect(row: Rect, label: &str) -> Option<Rect> {
    let width = u16::try_from(unicode_width::UnicodeWidthStr::width(label)).unwrap_or(u16::MAX);
    if row.width < width + SWITCH_GAP + 8 || row.height == 0 {
        return None;
    }
    Some(Rect {
        x: row.right() - width,
        width,
        height: 1,
        ..row
    })
}

/// The button around a footer button's text drawn at `rect`, the
/// switch's or the context ring's: its cells and a column either side.
/// It is marked and lit as a small [`crate::components::Button`] with
/// words.
#[must_use]
pub(crate) fn padded_button(rect: Rect) -> Rect {
    let x = rect.x.saturating_sub(BUTTON_PAD);
    Rect {
        x,
        width: rect.right().saturating_add(BUTTON_PAD) - x,
        ..rect
    }
}

impl App {
    /// Note the footer row drawn this frame, left of the context ring,
    /// for the pointer on the switch.
    pub fn set_footer_area(&mut self, area: Rect) {
        let row = Rect { height: 1, ..area };
        self.host.cloud.switch =
            switch_rect(row, &switch_label(&self.placement(), self.host_icons()))
                .map(padded_button);
    }

    /// Whether `column`, `row` is on the switch's button as last drawn.
    pub(in crate::app) fn on_placement_switch(&self, column: u16, row: u16) -> bool {
        contains(self.host.cloud.switch, column, row)
    }

    /// Whether the switch is lit under the pointer. It isn't while it
    /// shows a move, nor on another user's agent, where a click only
    /// says why nothing happens.
    #[must_use]
    pub(crate) fn placement_switch_lit(&self) -> bool {
        self.hover() == Some(HoverTarget::PlacementSwitch) && {
            let state = self.placement();
            state.moving.is_none() && foreign_owner(&state).is_none()
        }
    }

    /// Ask for the agent on screen to run at `placement`, and show the
    /// move on the switch at once.
    pub(in crate::app) fn request_placement(&mut self, placement: PlacementView) {
        let current = self.placement();
        if let Some(owner) = foreign_owner(&current) {
            let note = format!("Placed by {owner}; sign in as {owner} to manage it");
            self.notify(&note, NotificationType::Warning);
            return;
        }
        if current.moving.is_some() {
            self.notify("A move is already under way", NotificationType::Success);
            return;
        }
        // A coordinator can be placed even though its hub failed to start.
        // Send the same Cloud request from both the menu and /cloud to retry it.
        let retry_hub = current.placement == PlacementView::Cloud
            && placement == PlacementView::Cloud
            && self
                .channels()
                .iter()
                .any(|c| c.coordinator_id == self.active_agent_id);
        if current.placement == placement && !retry_hub {
            let note = format!(
                "This agent already runs {}",
                match placement {
                    PlacementView::Local => "on this machine",
                    PlacementView::Cloud => "in the cloud",
                }
            );
            self.notify(&note, NotificationType::Success);
            return;
        }
        if self.is_busy() {
            self.notify(
                "The agent is working; stop it or wait before moving it",
                NotificationType::Warning,
            );
            return;
        }
        self.queue_placement(current, placement, retry_hub);
    }

    fn queue_placement(
        &mut self,
        current: PlacementState,
        placement: PlacementView,
        retry_hub: bool,
    ) {
        let asked = self.try_send_event(UiEvent::SetPlacement {
            agent_id: self.active_agent_id.clone(),
            placement,
        });
        if !asked {
            self.notify(
                "Couldn’t queue the move. Try again.",
                NotificationType::Error,
            );
            return;
        }
        // Acknowledge on the input frame, even while the event loop is
        // restoring saved work. Only the hub can confirm a placement.
        let (label, notice) = match (placement, retry_hub) {
            (_, true) => ("checking cloud hub", "Cloud hub check queued"),
            (PlacementView::Cloud, _) => (current.placement.moving_label(), "Cloud move queued"),
            (PlacementView::Local, _) => (
                current.placement.moving_label(),
                "Move to this machine queued",
            ),
        };
        self.host.cloud.placements.insert(
            self.active_agent_id.clone(),
            PlacementState {
                moving: Some(label.into()),
                ..current
            },
        );
        self.notify(notice, NotificationType::Success);
    }

    /// A left press on the switch opens the placement menu (see
    /// `menu.rs`). Returns whether the press was on it.
    pub(in crate::app) fn click_placement_switch(&mut self, mouse: MouseEvent) -> bool {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left)
            || !self.on_placement_switch(mouse.column, mouse.row)
        {
            return false;
        }
        self.open_placement_menu();
        true
    }

    /// Start the sweep across the switch's label when `state`, the next
    /// placement of `agent_id`, ends its move on the other placement.
    pub(super) fn note_landing(&mut self, agent_id: &str, state: &PlacementState) {
        let landed = agent_id == self.active_agent_id
            && state.moving.is_none()
            && self
                .host
                .cloud
                .placements
                .get(agent_id)
                .is_some_and(|old| old.moving.is_some() && old.placement != state.placement);
        if landed {
            self.host.cloud.landed = Some(Landing {
                agent_id: agent_id.to_string(),
                frame: self.ticks.animation_frame,
                frames: shimmer_pass_frames(&switch_label(state, self.host_icons())),
            });
        }
    }

    /// How many frames into the sweep across the switch's new label this
    /// one is, while it runs.
    #[must_use]
    pub(crate) fn switch_sweep(&self) -> Option<usize> {
        let landing = self.host.cloud.landed.as_ref()?;
        let step = self.ticks.animation_frame.wrapping_sub(landing.frame);
        (landing.agent_id == self.active_agent_id && step < landing.frames).then_some(step)
    }

    /// Whether the switch changes from frame to frame: the agent on screen
    /// is moving, or its new label is being swept.
    pub(in crate::app) fn placement_switch_animating(&self) -> bool {
        self.host
            .cloud
            .placements
            .get(&self.active_agent_id)
            .is_some_and(|state| state.moving.is_some())
            || self.switch_sweep().is_some()
    }
}
