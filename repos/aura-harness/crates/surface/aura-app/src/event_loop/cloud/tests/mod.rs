//! Tests of the event loop's cloud side: owners, forwarded turns,
//! machine rows and boot consoles.

use super::boot::boot_updates;
use super::forward::{forward, TitleSink, Titles, TurnEnd, TurnExtras, CLOSED_EARLY};
use super::machine::machine_rows;
use super::submit::runs_on_machine;
use super::*;

mod boot_tests;
mod copy_note_tests;
mod forward_tests;
mod machine_tests;
mod owner_tests;
mod recovery_tests;

impl CloudState {
    /// Cloud state over `hub`, as a started hub leaves it.
    pub(in crate::event_loop) fn with_hub(hub: Arc<CloudHub>) -> Self {
        let state = Self::default();
        *state.shared.hub.lock() = Some(hub);
        state
    }
}
