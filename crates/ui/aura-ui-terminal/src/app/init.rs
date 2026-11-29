//! Building a new [`App`] with its initial state.

use super::*;

impl App {
    /// Create a new application instance.
    #[must_use]
    pub fn new() -> Self {
        Self {
            status: "Ready".to_string(),
            shell_prompt: shell_prompt::detect(),
            ..Self::default()
        }
    }
}
