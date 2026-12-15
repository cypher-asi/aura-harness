//! Input, copying, approvals and which panels are shown.

use super::*;
use crate::renderer::{Names, YOU};

impl App {
    /// Get the current input text.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input.text
    }

    /// Get the cursor position.
    #[must_use]
    pub const fn cursor_pos(&self) -> usize {
        self.input.cursor_pos
    }

    /// Get the scroll offset.
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// Messages, and the posts of the channel the agent on screen
    /// coordinates, along with the cache of the lines the open pane draws
    /// them as.
    pub(crate) fn chat_line_cache(
        &mut self,
    ) -> (
        (&VecDeque<Message>, &[ChannelPostView]),
        &mut ChatLineCache,
        GroupState<'_>,
    ) {
        let groups = GroupState {
            open: &self.chat.group_open,
            expand_all: self.chat.activity_expanded,
            turn_live: self.chat_state == AppState::Processing,
            plans: &self.chat.plan_open,
            records: Some(crate::renderer::RecordsState {
                open: &self.chat.records_open,
                items: &self.records.items,
            }),
        };
        let cache = if self.terminal_mode {
            self.chat.terminal_lines.set_prompt(&self.shell_prompt);
            &mut self.chat.terminal_lines
        } else {
            let names = self.chat_names();
            self.chat.chat_lines.set_names(names);
            // Plan cards follow their plans' steps: the plan the agent
            // works to first, then the plans its TASKS panel lists.
            let plans = (self.account.active_plan.iter()).chain(self.task_list.plans());
            self.chat.chat_lines.follow_plans(plans);
            &mut self.chat.chat_lines
        };
        let posts = self.channels.coordinator_posts(&self.active_agent_id);
        ((&self.messages, posts), cache, groups)
    }

    /// Whether the chat panel shows the terminal pane: the shell commands
    /// run this session, in place of the conversation.
    #[must_use]
    pub const fn terminal_pane(&self) -> bool {
        self.terminal_mode
    }

    /// Whether the terminal runs inline in the chat panel, as a terminal
    /// does: the prompt and what is typed follow the output in the
    /// panel's body, and no input box sits under the panel.
    #[must_use]
    pub(crate) fn terminal_inline(&self) -> bool {
        self.chat_tab() == super::ChatTab::Terminal && self.tab_minimizes_input()
    }

    /// Whether the input box is kept away under the chat panel, which
    /// then runs down to the footer: on a tab that minimizes it, or under
    /// a programmed agent's panel (the merge runner's, the supervisor's),
    /// which takes no messages. A prompt waiting for an answer (a login,
    /// a key) keeps the box outside TERMINAL, so it is never asked unseen.
    #[must_use]
    pub(crate) fn input_minimized(&self) -> bool {
        let answering = super::agent_views::input_is_prompt_answer(self.chat_state);
        self.tab_minimizes_input() || (self.programmed_panel_open() && !answering)
    }

    /// Whether the chat tab keeps the input box away
    /// ([`super::ChatTab::minimizes_input`]). A view over the body, a
    /// benchmark in its place, or an app with nothing to show keeps the
    /// box, so the prompt is never hidden under them; on SWARM so does a
    /// prompt waiting for an answer.
    fn tab_minimizes_input(&self) -> bool {
        let tab = self.chat_tab();
        let answering = tab == super::ChatTab::Swarm
            && super::agent_views::input_is_prompt_answer(self.chat_state);
        tab.minimizes_input()
            && !answering
            && self.detail_view().is_none()
            && !self.bench_draws_center()
            && !self.app_empty()
    }

    /// Whether a programmed agent's panel is over the chat: the merge
    /// runner's or the supervisor's. Neither agent takes messages, so the
    /// input box goes as it does on TERMINAL, and comes back when the
    /// panel closes or another agent comes on screen.
    #[must_use]
    pub fn programmed_panel_open(&self) -> bool {
        matches!(
            self.detail_view(),
            Some(super::DetailView::MergeRunner(_) | super::DetailView::Instance(_))
        )
    }

    /// Whether the input is minimized with no prompt in its place: SWARM,
    /// or under a programmed agent's panel.
    #[must_use]
    pub(crate) fn input_hidden(&self) -> bool {
        self.input_minimized() && !self.terminal_inline()
    }

    /// Whether the open pane has nothing to show.
    #[must_use]
    pub fn pane_is_empty(&self) -> bool {
        let has_posts = !self.terminal_mode
            && !self
                .channels
                .coordinator_posts(&self.active_agent_id)
                .is_empty();
        !has_posts
            && !self
                .messages
                .iter()
                .any(|m| m.shell_run().is_some() == self.terminal_mode)
    }

    /// Whether a copy is waiting for the next frame to be drawn.
    #[must_use]
    pub const fn copy_pending(&self) -> bool {
        self.select.copy_requested || self.select.copy_pending_text.is_some()
    }

    /// Ask for the current selection to be copied after the next frame:
    /// the input's, else the screen's. Returns `false` when nothing is
    /// selected.
    pub fn request_copy(&mut self) -> bool {
        if self.copy_text_selection() {
            return true;
        }
        self.select.copy_requested = self
            .select
            .selection
            .as_ref()
            .is_some_and(|s| !s.is_empty());
        self.select.copy_requested
    }

    /// The text to copy once per copy request: text asked for outright,
    /// else the selected text in `buffer` (the frame just drawn), with
    /// the glyphs the desktop animates as they show.
    pub fn take_copy_text(&mut self, buffer: &Buffer) -> Option<String> {
        let selection = std::mem::take(&mut self.select.copy_requested);
        if let Some(text) = self.select.copy_pending_text.take() {
            return Some(text);
        }
        if !selection {
            return None;
        }
        self.select.copy_label = None;
        let selection = self.select.selection.as_ref()?;
        let text = if self.host.panels {
            selection.text(&self.overlay_views(buffer))
        } else {
            selection.text(buffer)
        };
        let text = crate::animation::unhold(text, self.ticks.animation_frame);
        (!text.is_empty()).then_some(text)
    }

    /// Report the outcome of copying `chars` characters to the clipboard.
    ///
    /// The count of characters is the one amount here, so it takes
    /// thousands separators as every count the app shows does
    /// ([`format::format_count`]): `Copied 12,345 characters`. The text
    /// copied is never rewritten: the chat shows a message's numbers as
    /// they were written, and a copy matches the screen, so years, PR and
    /// queue numbers, hashes, versions, ports, ids, times and code all
    /// paste as they read.
    pub fn notify_copied(&mut self, chars: usize, result: &std::io::Result<()>) {
        self.ticks.redraw = true;
        let what = self.select.copy_label.take();
        let count = format::format_count(u64::try_from(chars).unwrap_or(u64::MAX));
        self.notifications.show(Some(match result {
            Ok(()) => (
                match what {
                    Some(what) => format!("Copied {what} ({count} characters)"),
                    None => format!(
                        "Copied {count} character{}",
                        if chars == 1 { "" } else { "s" }
                    ),
                },
                NotificationType::Success,
            ),
            Err(e) => (format!("Copy failed: {e}"), NotificationType::Error),
        }));
    }

    /// The approval prompt on screen: the oldest call still waiting.
    #[must_use]
    pub fn pending_approval(&self) -> Option<&PendingApproval> {
        self.pending.approvals.front()
    }

    /// How many calls of the chat on screen wait for an answer.
    #[must_use]
    pub fn pending_approval_count(&self) -> usize {
        self.pending.approvals.len()
    }

    /// Get the current notification.
    #[must_use]
    pub fn notification(&self) -> Option<&(String, NotificationType)> {
        self.notifications.current()
    }

    /// Show the current notification as if its box had opened and its
    /// words faded in: for tests outside this crate that draw it on the
    /// next frame rather than wait out the animation.
    #[doc(hidden)]
    pub fn settle_notification(&mut self) {
        self.notifications.settle();
        self.request_redraw();
    }

    /// Whether the notice's border or box is moving, so a front end that
    /// draws at the display's rate draws every frame until it stops.
    #[must_use]
    pub const fn notice_animating(&self) -> bool {
        self.notifications.animating()
    }

    /// When the notice on screen starts to fade out, so a front end that
    /// sleeps between frames wakes for it.
    #[must_use]
    pub fn notice_due(&self) -> Option<std::time::Instant> {
        self.notifications.due()
    }

    /// The lowest right panel's bottom border partway between two rows in
    /// the last frame, while a notice moves it, for a front end that draws
    /// it at the pixel it has reached.
    #[must_use]
    pub const fn notice_lift(&self) -> Option<&crate::app::NoticeLift> {
        self.notifications.lifted.as_ref()
    }

    /// Check if the Record panel is visible: wanted on screen
    /// ([`Self::record_panel_wanted`]) and the right column open.
    #[must_use]
    pub fn record_panel_visible(&self) -> bool {
        self.record_panel_wanted() && self.panels.side_open
    }

    /// Whether the Record panel belongs on screen, the hamburger aside. It
    /// hides while the side panel is maximized over it, and with no agent
    /// on screen.
    pub(crate) fn record_panel_wanted(&self) -> bool {
        self.shell.app.is_home()
            && self.panels.record_visible
            && !self.panels.chat_expanded
            && !self.side_maximized()
            && !self.no_agent_on_screen()
    }

    /// Whether the Record panel is drawn this frame: wanted, in a column
    /// open or sliding.
    pub(crate) fn record_panel_drawn(&self) -> bool {
        self.record_panel_wanted() && self.side_column_openness() > 0.0
    }

    /// Whether the side panel, shown, takes the Record panel's room too:
    /// the user maximized it, or the channel app is on screen, which has
    /// no Record panel and whose own panel fills the right column.
    pub(super) const fn side_maximized(&self) -> bool {
        self.channel_app() || (self.panels.side_expanded && self.panels.sandbox_visible)
    }

    /// Check if the Swarm panel is visible.
    #[must_use]
    pub const fn swarm_panel_visible(&self) -> bool {
        // Profile and Settings list their areas in it.
        !self.shell.app.is_home() || (self.panels.swarm_visible && !self.panels.chat_expanded)
    }

    /// Check if the Sandbox panel is visible: wanted on screen
    /// ([`Self::sandbox_panel_wanted`]) and the right column open.
    #[must_use]
    pub fn sandbox_panel_visible(&self) -> bool {
        self.sandbox_panel_wanted() && self.panels.side_open
    }

    /// Whether the Sandbox panel belongs on screen, the hamburger aside.
    /// While a channel is open it is the channel's panel, shown whatever
    /// the user did to the agent's; it hides with no agent on screen,
    /// which leaves it nothing to show.
    pub(crate) fn sandbox_panel_wanted(&self) -> bool {
        let shown = self.channel_open() || self.panels.sandbox_visible;
        // An open workflow's runs and settings take the right column, though
        // no agent is on screen with it.
        let something = !self.no_agent_on_screen() || self.workflow_on_screen();
        self.shell.app.is_home() && shown && !self.panels.chat_expanded && something
    }

    /// Whether the Sandbox panel is drawn this frame: wanted, in a column
    /// open or sliding.
    pub(crate) fn sandbox_panel_drawn(&self) -> bool {
        self.sandbox_panel_wanted() && self.side_column_openness() > 0.0
    }

    /// Whether the chat panel fills the screen, the other panels hidden.
    #[must_use]
    pub const fn chat_expanded(&self) -> bool {
        self.panels.chat_expanded
    }

    /// Expand the chat panel to fill the screen, or give the other panels
    /// their room back. The chat keeps whichever tab or view it shows.
    pub fn toggle_chat_expanded(&mut self) {
        self.panels.chat_expanded = !self.panels.chat_expanded;
    }

    /// Whether the side panel fills the right column, the Record panel
    /// above it hidden.
    #[must_use]
    pub const fn side_expanded(&self) -> bool {
        self.panels.side_expanded
    }

    /// Maximize the side panel over the Record panel, or put it back below
    /// it with the split it had. The channel app's panel fills the column
    /// anyway, so there this does nothing.
    pub fn toggle_side_expanded(&mut self) {
        if self.channel_app() {
            return;
        }
        self.panels.side_expanded = !self.panels.side_expanded;
    }

    /// Whether the right column, the Record panel above the side panel,
    /// is open and has something to show.
    #[must_use]
    pub fn side_column_shown(&self) -> bool {
        self.record_panel_visible() || self.sandbox_panel_visible()
    }
}

impl App {
    /// What the chat's headers call its agent and the user: the
    /// coordinator's label in a channel it coordinates, else the agent's
    /// code, or its name when it has none; the signed-in ZID user's name,
    /// or `You` with nobody signed in.
    fn chat_names(&self) -> Names {
        let agent = match self.channels.coordinated_by(&self.active_agent_id) {
            Some(channel) => coordinator_label(channel),
            None => self
                .known_agent(&self.active_agent_id)
                .map_or("Agent", |agent| {
                    (agent.code.as_deref())
                        .filter(|code| !code.is_empty())
                        .unwrap_or(&agent.name)
                }),
        };
        let user = (self.account.user.as_deref())
            .map(str::trim)
            .filter(|user| !user.is_empty())
            .unwrap_or(YOU);
        Names {
            agent: agent.to_string(),
            user: user.to_string(),
        }
    }
}

/// What the header over a reply of `channel`'s coordinator names it: its
/// code, else its name, else `coordinator` when it isn't among the
/// members.
fn coordinator_label(channel: &crate::events::ChannelSummary) -> &str {
    channel
        .members
        .iter()
        .find(|member| member.id == channel.coordinator_id)
        .map_or("coordinator", |member| {
            member
                .code
                .as_deref()
                .filter(|code| !code.is_empty())
                .unwrap_or(&member.name)
        })
}
