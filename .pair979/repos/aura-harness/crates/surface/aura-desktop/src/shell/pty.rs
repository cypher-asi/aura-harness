//! The TERMINAL tab's shells waking the window themselves.
//!
//! A shell's screen changing is the one thing the window draws that
//! doesn't come through the session's commands. Those are shared with
//! every agent of the swarm and applied a few milliseconds' worth at a
//! time, so a busy session would hold the shell's output back behind
//! thousands of them, and the shell's parser behind a full channel. The
//! shell instead calls the window's waker on its own thread the moment
//! its screen changes after a frame drew it ([`aura_exec_pty::Waker`]);
//! the window then asks for the next frame as for a key.

use super::Shell;

impl Shell {
    /// Wake the window with `waker` when a shell's screen changes, then
    /// call [`Self::terminal_changed`].
    pub fn set_terminal_waker(&mut self, waker: &aura_exec_pty::Waker) {
        self.tabs.set_terminal_waker(waker);
    }

    /// A shell's screen changed: the next frame draws it when the tab in
    /// front shows that shell. A shell off screen is drawn when it comes
    /// back.
    pub fn terminal_changed(&mut self) {
        if self.tabs.front_mut().tui.terminal_changed() {
            self.dirty = true;
        }
    }
}
