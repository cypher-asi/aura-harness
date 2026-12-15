//! The placement menu the footer's switch opens: "Run on this machine"
//! and "Run in the cloud", through the app's one context menu, the item
//! for where the agent runs now marked `current`. Picking one asks for
//! the move as `/local` and `/cloud` do.

use super::switch::foreign_owner;
use crate::app::context_menu::{ContextMenu, MenuItem, MenuTarget};
use crate::app::{App, AppState};
use crate::host::PlacementView;
use ratatui::layout::Position;

/// The placement menu's items, in order.
const ITEMS: [MenuItem; 2] = [MenuItem::RunLocal, MenuItem::RunCloud];

/// The placement an item of the placement menu asks for.
const fn placement_of_item(item: MenuItem) -> Option<PlacementView> {
    match item {
        MenuItem::RunLocal => Some(PlacementView::Local),
        MenuItem::RunCloud => Some(PlacementView::Cloud),
        _ => None,
    }
}

impl App {
    /// Open the placement menu of the agent on screen above the switch,
    /// the other placement highlighted so Enter moves it. While the
    /// switch shows a move, on another user's agent, or where no menu
    /// is drawn, ask for the flip instead, which says why nothing
    /// happens or moves it.
    pub(super) fn open_placement_menu(&mut self) {
        let state = self.placement();
        let menu_shown = matches!(self.state(), AppState::Idle | AppState::Processing);
        let movable = state.moving.is_none() && foreign_owner(&state).is_none();
        let Some(anchor) = self.host.cloud.switch.filter(|_| menu_shown && movable) else {
            self.request_placement(state.placement.flipped());
            return;
        };
        let other = state.placement.flipped();
        let mut menu = ContextMenu::new(
            MenuTarget::Placement(self.active_agent_id.clone()),
            ITEMS.to_vec(),
            Position::new(anchor.x, anchor.y),
        );
        menu.selected = ITEMS
            .iter()
            .position(|&item| placement_of_item(item) == Some(other))
            .unwrap_or_default();
        self.context_menu = Some(menu);
    }

    /// Run `item` of the placement menu opened on agent `id`: ask for
    /// its move, while it is still the agent on screen.
    pub(in crate::app) fn run_placement_item(&mut self, item: MenuItem, id: &str) {
        if id != self.active_agent_id {
            return;
        }
        if let Some(placement) = placement_of_item(item) {
            self.request_placement(placement);
        }
    }
}
