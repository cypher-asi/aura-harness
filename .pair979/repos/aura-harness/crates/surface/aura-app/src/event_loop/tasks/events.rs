//! The task board itself, and the finished tasks and written plans it
//! tells the workflows waiting for them (`TaskFinished`, `PlanWritten`).

use super::*;

/// Every agent's current task, kept on disk as it moves on and shown in
/// the TASKS tab of the agent on screen when it is in that agent's
/// workspace.
#[derive(Default)]
pub struct TaskBoard {
    pub(super) ui: Option<(mpsc::Sender<UiCommand>, RecordPanelAgent)>,
    pub(super) board: Mutex<Board>,
    /// Where finished tasks and written plans go to start workflows
    pub(super) events: std::sync::OnceLock<crate::event_loop::workflows::EventSender>,
}

impl TaskBoard {
    /// A board that shows the tasks through `commands`, in the TASKS tab
    /// of the agent `shown` says is on screen.
    #[must_use]
    pub fn new(commands: mpsc::Sender<UiCommand>, shown: RecordPanelAgent) -> Self {
        Self {
            ui: Some((commands, shown)),
            board: Mutex::default(),
            events: std::sync::OnceLock::new(),
        }
    }

    /// Send finished tasks and written plans to `events`, from now on.
    pub(crate) fn set_events(&self, events: crate::event_loop::workflows::EventSender) {
        let _ = self.events.set(events);
    }

    pub(super) fn send_event(&self, event: crate::event_loop::workflows::AppEvent) {
        if let Some(events) = self.events.get() {
            let _ = events.send(event);
        }
    }
}
