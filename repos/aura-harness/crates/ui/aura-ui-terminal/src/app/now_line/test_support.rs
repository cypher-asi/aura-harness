//! What tests of the status rows set up: swipes over, members that have
//! worked a while, tools that have run a while, and how often a line was
//! read from a chat.

use super::SLIDE;
use crate::app::App;
use crate::components::Activity;
use std::time::{Duration, Instant};

impl App {
    /// Treat every swipe as over, so the next frame shows the new line
    /// still.
    pub(crate) fn expire_status_slides(&mut self) {
        let started = Instant::now()
            .checked_sub(SLIDE)
            .unwrap_or_else(Instant::now);
        for motion in self.now.motion.values_mut() {
            motion.started = started;
        }
    }

    /// How many status lines were read from a chat so far.
    pub(crate) fn now_lines_computed(&self) -> usize {
        self.now.computed.get()
    }

    /// Read every member's line from its chat every frame, as before the
    /// lines were kept, when `off`.
    pub(crate) fn set_now_memo_off(&mut self, off: bool) {
        self.now.memo_off = off;
    }

    /// Have `agent`'s row shown it at work for `by` longer.
    pub(crate) fn age_member_work(&mut self, agent: &str, by: Duration) {
        if let Some(since) = self
            .now
            .motion
            .get_mut(agent)
            .and_then(|m| m.live_since.as_mut())
        {
            *since = since.checked_sub(by).unwrap_or(*since);
        }
    }

    /// Start `agent`'s tools `by` earlier, as if they had run that long.
    pub(crate) fn age_tools(&mut self, agent: &str, by: Duration) {
        self.now.memo.get_mut().forget(agent);
        let Some(messages) = self.agent_messages_mut(agent) else {
            return;
        };
        for message in messages.iter_mut() {
            message.update_activity(|activity| {
                if let Activity::Tool(tool) = activity {
                    tool.started = tool.started.and_then(|started| started.checked_sub(by));
                }
            });
        }
    }
}
