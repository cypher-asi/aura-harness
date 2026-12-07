//! Notifications, cancelling, ticks and redraws.

use super::*;
use crate::pace::AnimationPace;

impl App {
    /// Clear the current notification.
    pub fn clear_notification(&mut self) {
        self.notifications.show(None);
    }

    /// Move the notice's border and fades forward to the frame's time,
    /// for a frame that draws the border afresh.
    pub(crate) fn stage_notification(&mut self) {
        let now = self.frame_now();
        self.notifications.stage(now);
        self.notifications.lifted = None;
    }

    /// How long the notification on screen has been showing as of the
    /// frame being drawn; zero before its timer starts.
    #[must_use]
    pub(crate) fn notification_age(&self) -> Duration {
        self.notifications.age(self.frame_now())
    }

    /// Keep the notification on screen until it has scrolled for `read`,
    /// and a moment after.
    pub(crate) fn hold_notification_for(&mut self, read: Duration) {
        self.notifications.hold_for(read);
    }

    /// Cancel the turn of the agent on screen.
    pub fn cancel(&mut self) {
        if self.is_busy() {
            self.request_stop(self.active_agent_id.clone());
        }
    }

    /// Queue the request; only session commands can confirm the turn ended.
    pub(super) fn request_stop(&mut self, agent_id: String) {
        let active = agent_id == self.active_agent_id;
        let target = format!(": {agent_id}");
        let (message, kind) = if self.try_send_event(UiEvent::Cancel(agent_id)) {
            ("Stop requested", NotificationType::Success)
        } else {
            ("Could not send Stop request", NotificationType::Error)
        };
        if active {
            self.status = message.to_string();
        }
        self.notifications
            .show(Some((format!("{message}{target}"), kind)));
    }

    /// Stop the commands the agent on screen is running. Its turn goes on
    /// with what they printed.
    pub fn stop_command(&mut self) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::StopCommand(self.active_agent_id.clone()));
        }
    }

    /// Add a message to the conversation.
    pub fn add_message(&mut self, message: Message) {
        self.messages.push_back(message);
        while self.messages.len() > MAX_MESSAGES {
            self.messages.pop_front();
        }
    }

    /// Send `event` to the session. Returns whether it went out.
    pub(super) fn try_send_event(&self, event: UiEvent) -> bool {
        self.link
            .event_tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(event).is_ok())
    }

    /// Process pending updates from the command channel, and scroll the
    /// chat under a selection held past its top or bottom.
    pub fn tick(&mut self) {
        let shown = self.start_tick();
        self.receive_commands();
        self.finish_tick(shown);
    }

    /// [`Self::tick`] leaving the agents' commands in their channel, for
    /// the tick right after input: the frame that shows a key doesn't
    /// wait for them to be applied first.
    pub fn tick_after_input(&mut self) {
        let shown = self.start_tick();
        self.finish_tick(shown);
    }

    /// Expire the notification on screen and scroll under a held
    /// selection. Returns whether a notification was showing, which the
    /// tick draws out.
    fn start_tick(&mut self) -> bool {
        let shown = self.notifications.busy();
        // A notice lets go on the system's clock, frame or no frame.
        self.notifications.stage(Instant::now());
        self.scroll_held_selection();
        shown
    }

    /// What a tick does once the agents' commands are in, and the
    /// animations' steps at the pace set. `shown` is a notification that
    /// was on screen.
    fn finish_tick(&mut self, shown: bool) {
        self.redraw_highlighted_code();
        if self.ticks.sandbox_stale && self.panels.sandbox_visible {
            self.ticks.sandbox_stale = false;
            self.sandbox.refresh();
            self.ticks.redraw = true;
        }
        self.timed_steps();
        self.expire_copied();
        self.ask_sandbox_listings();
        self.poll_file_lookup();
        self.refresh_live_log();
        self.refresh_repo_tab();
        if !self.is_busy() {
            self.reload_shed_chat();
        }

        if self.is_busy() {
            self.ticks.processing_since.get_or_insert_with(Instant::now);
        } else {
            self.ticks.processing_since = None;
        }
        for _ in 0..self.tick_steps(shown) {
            self.advance_animation(shown, false);
        }
    }

    /// Draw spinners, the working line's light and aura rings as still
    /// marks, so the desktop can move them by retouching quads.
    pub fn set_instanced_motion(&mut self, on: bool) {
        self.ticks.instanced = on;
    }

    /// How often the loading animation steps from the next tick on.
    pub fn set_animation_pace(&mut self, pace: AnimationPace) {
        self.ticks.pace = pace;
    }

    /// Whether the host takes the loading animation's second step of a
    /// tick between ticks ([`Self::step_animation`]): at full pace, while
    /// that step only retouches quads.
    #[must_use]
    pub fn steps_between_ticks(&self) -> bool {
        self.ticks.pace == AnimationPace::Twice && self.animates_in_place() && self.animating()
    }

    /// The steps the animations take on this tick: two at full pace
    /// unless the host takes the second between ticks, and none every
    /// other tick at the slowest while only the loading animation moves.
    fn tick_steps(&mut self, shown: bool) -> usize {
        match self.ticks.pace {
            AnimationPace::Twice if self.animates_in_place() => 1,
            AnimationPace::Twice => 2,
            AnimationPace::Once => 1,
            AnimationPace::EveryOther => {
                let skip = !self.ticks.skipped && !shown && !self.cells_move();
                self.ticks.skipped = skip;
                usize::from(!skip)
            }
        }
    }

    /// Whether the last step only moved a spinner, a working line's light
    /// or an aura ring. Cleared when read.
    pub fn take_motion(&mut self) -> bool {
        std::mem::take(&mut self.ticks.motion)
    }

    /// Whether a loading animation can move by retouching quads. Fades,
    /// slides and the placement switch still change the cells themselves.
    #[must_use]
    pub fn animates_in_place(&self) -> bool {
        self.ticks.instanced && !self.cells_move()
    }

    /// Something on screen changes with the frame besides a spinner, the
    /// working line's light and an aura ring.
    fn cells_move(&self) -> bool {
        self.chat_fading().is_some()
            || self.chat_jumping()
            || self.code_coloring()
            || self
                .messages
                .iter()
                .rev()
                .any(|message| message.is_live_boot())
            || self.log.fading(self.frame_now()).is_some()
            || self.placement_switch_animating()
            || self.selection_scrolling()
            || self.status_sliding()
            || self.notifications.busy()
            || self.tabs_swiping()
            || self.bar_end_fading()
    }

    /// Advance spinners, the working line's light and the other
    /// frame-counted animations by the second step of a tick, taken
    /// halfway to the next while [`Self::steps_between_ticks`].
    pub fn step_animation(&mut self) {
        self.advance_animation(self.notifications.busy(), true);
    }

    /// One step of the animations, as a tick takes it or `between` ticks.
    /// `shown` is a notification that was on screen, which still draws
    /// out for this step. On the desktop a step between ticks retouches
    /// the quads already on screen when only the loading animation moves.
    fn advance_animation(&mut self, shown: bool, between: bool) {
        if shown || self.animating() {
            self.ticks.animation_frame = self.ticks.animation_frame.wrapping_add(1);
            if between && self.animates_in_place() {
                self.ticks.motion = true;
            } else {
                self.ticks.redraw = true;
            }
        }
    }

    /// What time moves on its own between frames: a drag held past a
    /// list's edge scrolls it, and a QUEUE time, a chat header's time, a
    /// merge under test in the to-do drawer or on SWARM, a time of the
    /// merge over the chat that reads differently by now, or a FILES tab
    /// that has waited long enough to say it is loading draws the screen
    /// again.
    fn timed_steps(&mut self) {
        self.reorder_tick();
        let queue = self.take_channel_queue_time_due();
        let chat = self.take_chat_time_due();
        let merges = self.take_todo_merge_due();
        let entry = self.take_merge_entry_due();
        let files = self.take_files_loading_due();
        let swarm = self.take_swarm_due();
        let plan = self.take_plan_wait_due();
        if queue || chat || merges || entry || files || swarm || plan {
            self.ticks.redraw = true;
        }
    }

    /// Note when a sender and time header on the chat's `rows`, those on
    /// screen this frame, next reads differently. A chat not drawn notes
    /// nothing, so headers off screen never wake the UI.
    pub(crate) fn note_chat_times(&mut self, rows: &std::ops::Range<usize>) {
        let due = if self.terminal_mode {
            None
        } else {
            self.chat.chat_lines.time_due(rows)
        };
        self.chat.time_due = due.map(|left| Instant::now() + left);
    }

    /// Whether a chat header's time on screen reads differently by now,
    /// so the screen is drawn again; the next draw notes when the next one
    /// does.
    pub(crate) fn take_chat_time_due(&mut self) -> bool {
        let due = self.chat.time_due.is_some_and(|due| Instant::now() >= due);
        if due {
            self.chat.time_due = None;
        }
        due
    }

    /// Whether the screen may look different since this was last called:
    /// a command changed what it shows, a tick turned a spinner, or
    /// something it shows changed with time. Commands for agents off
    /// screen count only when they change something on it (a
    /// notification, the projects list's marks). The host draws when this
    /// says so, and after input, which this doesn't track.
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.ticks.redraw)
    }

    /// Have the next [`Self::take_redraw`] say the screen changed.
    pub fn request_redraw(&mut self) {
        self.ticks.redraw = true;
    }

    /// Whether the next [`Self::take_redraw`] says the screen changed,
    /// without taking it.
    #[must_use]
    pub const fn redraw_pending(&self) -> bool {
        self.ticks.redraw
    }

    /// Note whether the frame just drawn has code drawn plain while
    /// another thread highlights it: `Some` of how much highlighting was
    /// done later before the frame.
    pub(crate) const fn drew_plain_code(&mut self, since: Option<u64>) {
        self.ticks.plain = since;
    }

    /// Whether the frame last drawn has code drawn plain that another
    /// thread is highlighting.
    pub(crate) fn code_coloring(&self) -> bool {
        self.ticks.plain.is_some() && crate::components::syntax::coloring()
    }

    /// Draw again once another thread has highlighted code the last
    /// frame drew plain.
    fn redraw_highlighted_code(&mut self) {
        let colored = crate::components::syntax::colored();
        if self.ticks.plain.is_some_and(|since| since != colored) {
            self.ticks.plain = None;
            self.ticks.redraw = true;
        }
    }

    /// Scroll the chat under a selection held past its top or bottom, or
    /// the input box under a drag held past its text, a step every
    /// [`SELECTION_SCROLL_EVERY`].
    fn scroll_held_selection(&mut self) {
        if !self.selection_scrolling() {
            self.select.selection_scrolled = None;
        } else if self
            .select
            .selection_scrolled
            .is_none_or(|at| at.elapsed() >= SELECTION_SCROLL_EVERY)
        {
            self.scroll_selection();
            self.step_input_drag();
            self.step_field_drag();
            self.select.selection_scrolled = Some(Instant::now());
        }
    }

    /// Whether the screen changes from tick to tick: a spinner turns for
    /// an agent, task or process at work, a notification scrolls, a
    /// selection held past the chat's edge scrolls it, or the chat, the
    /// LOG tab, BENCH or the placement switch animates.
    #[must_use]
    pub fn animating(&self) -> bool {
        self.animates_every_tick() || self.spinners_turning()
    }

    /// Whether what changes from tick to tick is more than spinner glyphs:
    /// the agent on screen at work, a notification, a selection scrolling
    /// the chat, the chat, the LOG tab, BENCH or the placement switch
    /// animating, or a copy button showing it copied until it reverts.
    pub(super) fn animates_every_tick(&self) -> bool {
        self.is_busy()
            || self.notifications.busy()
            || self.selection_scrolling()
            || self.bench_animating()
            || self.log_animating()
            || self.chat_animating()
            || self.placement_switch_animating()
            || self.status_sliding()
            || self.copy_flashing()
            || self.bar_end_fading()
    }

    /// Whether a spinner turns for an agent, task, process or merge at
    /// work, or a new channel's repo set-up.
    pub(super) fn spinners_turning(&self) -> bool {
        // A cloud start's row shows its step's time and a spinner, which
        // must move while it starts.
        let at_a_step = |agent: &crate::events::AgentSummary| {
            agent.starting || (agent.start_step.is_some() && agent.error.is_none())
        };
        self.agents
            .iter()
            .any(|agent| agent.running || at_a_step(agent))
            || self.open_channel().is_some_and(|channel| {
                channel
                    .members
                    .iter()
                    .any(|member| self.agent_thinking(member) || at_a_step(member))
            })
            || self
                .task_list
                .tasks()
                .iter()
                .any(|task| task.state == crate::events::TaskState::Running)
            || self
                .side
                .processes
                .items
                .iter()
                .any(|process| process.status == crate::events::ProcessStatus::Running)
            || self
                .open_channel_queue()
                .is_some_and(|queue| !queue.running().is_empty())
            || self.channel_setups_running()
    }
}
