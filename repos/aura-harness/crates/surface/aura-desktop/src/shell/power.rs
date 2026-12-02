//! How the window ends: the power menu's choice in a tab, and the
//! session going away.

use super::{Effect, Shell};
use aura_ui_terminal::PowerExit;

impl Shell {
    /// How the power menu said the window ends, once a tab's did: the
    /// window closes then, and its host quits, restarts or leaves at once.
    pub const fn power_exit(&self) -> Option<PowerExit> {
        self.power_exit
    }

    /// Close the window the first time a tab's power menu decides how
    /// the app ends. Every tab shows a stop, so any of them may.
    pub(super) fn note_power_exit(&mut self) {
        if self.power_exit.is_some() {
            return;
        }
        self.power_exit = self.tabs.iter().find_map(|tab| tab.tui.power_exit());
        if self.power_exit.is_some() {
            self.effects.push(Effect::Exit);
        }
    }

    /// The session closed its end of the command channel. A power stop
    /// under way counts as over, as a session without one (the demo)
    /// says no more.
    pub fn session_ended(&mut self) {
        tracing::warn!("the agent session closed its command channel");
        for tab in self.tabs.iter_mut() {
            tab.tui.session_gone();
        }
        self.dirty = true;
    }
}
