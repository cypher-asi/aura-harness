//! Agent, model and account details, chat width and spinners.

use super::*;

impl App {
    /// File tree of the active agent's sandbox.
    #[must_use]
    pub const fn sandbox(&self) -> &SandboxTree {
        &self.sandbox
    }

    /// Get the active agent ID.
    #[must_use]
    pub fn active_agent_id(&self) -> &str {
        &self.active_agent_id
    }

    /// Check if the API is active.
    #[must_use]
    pub fn api_active(&self) -> bool {
        self.account.api_active == Some(true)
    }

    /// Whether the API server has reported that it is down: false before
    /// its first report, so the status line raises no alarm at start.
    #[must_use]
    pub fn api_down(&self) -> bool {
        self.account.api_active == Some(false)
    }

    /// The Postgres sync's line while its database is offline.
    #[must_use]
    pub fn db_sync(&self) -> Option<&str> {
        self.account.db_sync.as_deref()
    }

    /// Whether the phone link is on, as the session last said; `None`
    /// where there is no phone link.
    #[must_use]
    pub const fn phone_link(&self) -> Option<bool> {
        self.account.phone_link
    }

    /// Models offered by the selector.
    #[must_use]
    pub fn models(&self) -> &[ModelOptionView] {
        &self.account.models
    }

    /// Id of the model used for the next turn (empty until the kernel reports it).
    #[must_use]
    pub fn current_model(&self) -> &str {
        &self.account.current_model
    }

    /// The model and route Gate sends the next turn to, `None` for a
    /// pinned model.
    #[must_use]
    pub fn model_route(&self) -> Option<&str> {
        self.account.model_route.as_deref()
    }

    /// Thinking level pinned for every turn (`high`, `off`, ...), `None`
    /// when each model picks its own.
    #[must_use]
    pub fn thinking(&self) -> Option<&str> {
        self.account.thinking.as_deref()
    }

    /// Selector entry for the current model, if listed.
    #[must_use]
    pub fn current_model_option(&self) -> Option<&ModelOptionView> {
        self.account
            .models
            .iter()
            .find(|m| m.id == self.account.current_model)
    }

    /// Logged-in user's display name (`None` = guest).
    #[must_use]
    pub fn user(&self) -> Option<&str> {
        self.account.user.as_deref()
    }

    /// Labels of the usable linked plans (e.g. "Claude").
    #[must_use]
    pub fn plans(&self) -> &[String] {
        &self.account.plans
    }

    /// Work mode of the agent on screen.
    #[must_use]
    pub fn mode(&self) -> crate::mode_command::PermissionMode {
        self.hud.mode.unwrap_or_default()
    }

    /// Approval level of the agent on screen; `None` until the event loop
    /// reports it.
    #[must_use]
    pub const fn approval(&self) -> Option<crate::mode_command::ApprovalLevel> {
        self.hud.approval
    }

    /// The active agent's current plan.
    #[must_use]
    pub const fn active_plan(&self) -> Option<&PlanView> {
        self.account.active_plan.as_ref()
    }

    /// Bash-style `[user@host dir]$ ` prompt shown before the input line at
    /// the terminal prompt.
    #[must_use]
    pub fn shell_prompt(&self) -> &str {
        &self.shell_prompt
    }

    #[cfg(test)]
    pub(crate) fn set_shell_prompt(&mut self, prompt: &str) {
        self.shell_prompt = prompt.to_string();
    }

    /// Whether the input line shows the terminal prompt and Enter runs it
    /// as a shell command. Prompts that ask for a value (login, folder)
    /// take the line over while they are open.
    #[must_use]
    pub const fn input_is_command(&self) -> bool {
        self.terminal_mode
            && !matches!(
                self.state(),
                AppState::LoginEmail
                    | AppState::LoginPassword
                    | AppState::LinkCode
                    | AppState::IntegrationInput
                    | AppState::WorkflowInput
                    | AppState::AttachPath
                    | AppState::SelectingFolder
                    | AppState::Form
            )
    }

    /// Record the width of the chat text area drawn this frame.
    pub fn set_chat_width(&mut self, width: u16) {
        self.chat.width = width;
    }

    /// Width of the chat text area drawn last frame.
    #[cfg(test)]
    pub(crate) const fn chat_width(&self) -> u16 {
        self.chat.width
    }

    /// Terminal width for a command, matching where its output is drawn.
    pub(crate) fn command_columns(&self) -> u16 {
        if self.chat.width == 0 {
            return DEFAULT_COMMAND_COLUMNS;
        }
        self.chat.width.max(MIN_COMMAND_COLUMNS)
    }

    /// Model selector state (tab, filter, highlighted row).
    #[must_use]
    pub const fn model_picker(&self) -> &ModelPicker {
        &self.account.model_picker
    }

    /// Where the model selector and its rows were drawn this frame.
    pub fn set_model_picker_layout(&mut self, layout: PickerLayout) {
        self.account.model_picker_layout = layout;
    }

    /// Get the current spinner character for animations.
    #[must_use]
    pub fn spinner_char(&self) -> &'static str {
        if self.ticks.instanced {
            return crate::animation::HELD_SPINNER_MARK;
        }
        crate::animation::braille_frame_str(self.ticks.animation_frame)
    }

    /// The spinner of the item `key` names, such as an agent's id: the
    /// shared spinner shifted by the item's own phase
    /// ([`crate::animation::spinner_phase`]), so busy items side by side
    /// don't turn in lockstep while each keeps its phase on every frame.
    #[must_use]
    pub fn spinner_char_for(&self, key: &str) -> &'static str {
        let phase = crate::animation::spinner_phase(key);
        if self.ticks.instanced {
            return crate::animation::held_spinner_mark(phase);
        }
        crate::animation::braille_frame_str(self.ticks.animation_frame.wrapping_add(phase))
    }

    /// Pin the animation to frame `frame`, as a fixed clock for tests.
    #[cfg(test)]
    pub(crate) const fn set_animation_frame(&mut self, frame: usize) {
        self.ticks.animation_frame = frame;
    }

    /// The wall clock in Unix seconds that times on screen are drawn at,
    /// such as when a waiting merge should start.
    #[must_use]
    pub(crate) fn unix_now(&self) -> i64 {
        self.ticks
            .clock
            .unwrap_or_else(|| chrono::Utc::now().timestamp())
    }

    /// Pin the wall clock to `secs` (Unix seconds), as a fixed clock for
    /// tests: frames drawn a second apart then read the same times.
    #[cfg(test)]
    pub(crate) const fn pin_clock(&mut self, secs: i64) {
        self.ticks.clock = Some(secs);
    }

    /// Pin every clock the chat reads to `secs` (Unix seconds), for
    /// tests that draw it frame after frame: the wall clock, the chat's
    /// waits for its history, and the headers' times.
    #[cfg(test)]
    pub(crate) fn pin_chat_clocks(&mut self, secs: i64) {
        self.pin_clock(secs);
        self.hold_loading_waits();
        if let Some(now) = chrono::DateTime::from_timestamp(secs, 0) {
            self.chat.chat_lines.set_clock(now.fixed_offset());
        }
    }

    /// Frames drawn so far, to step animations by.
    #[must_use]
    pub const fn animation_frame(&self) -> usize {
        self.ticks.animation_frame
    }

    /// Current frame of the ring shown beside thinking agents, drawn in
    /// the theme's accent.
    #[must_use]
    pub fn aura_frame(&self) -> String {
        if self.ticks.instanced {
            return crate::animation::HELD_AURA_MARK.to_string();
        }
        crate::animation::aura_ring(self.ticks.animation_frame)
    }

    /// Get the records list.
    #[must_use]
    pub const fn records(&self) -> &VecDeque<RecordSummary> {
        &self.records.items
    }

    /// Get the selected record index.
    #[must_use]
    pub const fn selected_record(&self) -> usize {
        self.records.selected
    }

    /// Get the records scroll offset.
    #[must_use]
    pub const fn records_scroll(&self) -> usize {
        self.records.scroll
    }
}
