//! A connection or provider wait must never look like model reasoning.

use super::*;
use crate::events::UiCommand;

#[test]
fn the_chat_shows_waits_and_clears_them_when_real_progress_arrives() {
    for status in [
        "Waiting for the turn already running on its machine",
        "Reconnecting…",
        "Retrying in 8s after a 529 overload (attempt 4)",
        "Following its turn on the cloud machine",
    ] {
        let mut app = crate::App::new();
        submit_message(&mut app, "continue");
        app.process_command(UiCommand::SetStatus(status.into()));
        let shown = render_rows(&mut app, 160).join("\n");
        assert!(shown.contains(status), "{shown}");
        assert!(!shown.contains("Thinking…"), "{shown}");
        app.process_command(UiCommand::AppendThinking("actual progress".into()));
        let shown = render_rows(&mut app, 160).join("\n");
        assert!(shown.contains("Thinking…"), "{shown}");
        assert!(!shown.contains(status), "{shown}");
    }
}
