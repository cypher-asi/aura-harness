//! One chat per agent.
//!
//! Agents work in parallel, so the chat on screen is only one of several
//! that are changing. The chat of the active agent lives in the `App`
//! fields the rest of the UI reads; the chats of the other agents are kept
//! as [`AgentView`]s and swapped in when their agent becomes active. Each
//! view also keeps the chat panel's tab its agent was left on, so the
//! agent comes back on it; an agent never shown opens on CHAT. What was
//! typed on the input line stays with its agent too: leaving an agent puts
//! its drafts aside, the message and the command (`chat_drafts`), and
//! coming back to it puts back the one its tab types.
//!
//! The right column comes back with its agent as well: the Record panel's
//! records and the Sandbox tree are held in the view, highlight, scroll
//! and opened folders included, and the PROCESSES, TRACE and TASKS lists
//! put their highlight back on the row it was on once they are filtered
//! for the agent again. What the session sends on the switch only brings
//! them up to date.
//!
//! A chat that holds its agent's history (`loaded`) comes back on screen
//! at once. One that doesn't waits for it blank until the history (a
//! `LoadConversation`) or word that the live chat is current
//! (`ChatReady`) arrives, and is shown then. A wait longer than
//! [`LOADING_DELAY`] says it is loading, and the chat that ends it fades
//! in over [`FADE_IN`](super::run_log::FADE_IN). The loading state is
//! swapped with the rest of the chat, so an answer for an agent no longer
//! on screen still ends its wait.

use super::chat_view::EarlyPolicy;
use super::chat_waiting::ChatWait;
use super::run_log::{fade_progress, LOADING_DELAY};
use super::sandbox::SandboxTree;
use super::scroll::ChatPlace;
use super::side_scope::ListPlaces;
use super::{hud::Hud, App, AppState, ChatTab, PendingApproval};
use crate::{components::Message, events::RecordSummary, renderer::ChatLineCache};
use std::collections::{HashMap, VecDeque};
use std::mem;
use std::time::Instant;
mod offscreen;
mod shed;

/// The chat of an agent that is not on screen.
pub(crate) struct AgentView {
    messages: VecDeque<Message>,
    streaming_content: String,
    early_policies: Vec<EarlyPolicy>,
    status: String,
    processing_since: Option<Instant>,
    scroll: ChatPlace,
    group_open: HashMap<u64, bool>,
    /// Its open or closed records rows, as `ChatView::records_open`
    records_open: HashMap<u64, bool>,
    /// Its plan cards the user opened or folded, as `ChatView::plan_open`
    plan_open: HashMap<u64, bool>,
    chat_lines: ChatLineCache,
    pending_approvals: VecDeque<PendingApproval>,
    hud: Hud,
    /// The chat panel's tab the agent was left on, shown again with it
    chat_tab: ChatTab,
    /// Whether the agent has a turn in flight
    busy: bool,
    /// Whether the chat holds the agent's history, so showing it again
    /// needs no reload. A chat built only from what the agent sent while
    /// off screen does not.
    pub(super) loaded: bool,
    /// Since when the chat has waited for its history
    waiting: Option<ChatWait>,
    /// When the history it waited for arrived, to fade it in
    revealed_at: Option<Instant>,
    /// The Record panel's records, highlight and scroll
    records: VecDeque<RecordSummary>,
    selected_record: usize,
    records_scroll: usize,
    /// The Sandbox tree, with its opened folders and highlight, and scroll
    sandbox: SandboxTree,
    sandbox_scroll: usize,
    /// Where the side panel's lists were, once the agent was on screen
    list_places: Option<ListPlaces>,
    /// Whether the chat was let go of off screen (see `shed`)
    shed: bool,
}

impl Default for AgentView {
    fn default() -> Self {
        Self {
            messages: VecDeque::new(),
            streaming_content: String::new(),
            early_policies: Vec::new(),
            status: "Ready".to_string(),
            processing_since: None,
            scroll: ChatPlace::default(),
            group_open: HashMap::new(),
            records_open: HashMap::new(),
            plan_open: HashMap::new(),
            chat_lines: ChatLineCache::default(),
            pending_approvals: VecDeque::new(),
            hud: Hud::default(),
            chat_tab: ChatTab::Chat,
            busy: false,
            loaded: false,
            waiting: None,
            revealed_at: None,
            records: VecDeque::new(),
            selected_record: 0,
            records_scroll: 0,
            sandbox: SandboxTree::default(),
            sandbox_scroll: 0,
            list_places: None,
            shed: false,
        }
    }
}

/// Whether `state` means the chat's agent has a turn in flight.
const fn is_busy(state: AppState) -> bool {
    matches!(state, AppState::Processing | AppState::AwaitingApproval)
}

/// Whether the input holds a prompt's answer (an email, a password, a
/// code, a key), not the chat's draft.
pub(super) const fn input_is_prompt_answer(state: AppState) -> bool {
    use AppState::WorkflowInput as Name;
    use AppState::{AttachPath, IntegrationInput as Key, LinkCode as Code, LoginEmail};
    matches!(
        state,
        LoginEmail | AppState::LoginPassword | Code | Key | Name | AttachPath
    )
}

impl App {
    /// The messages of `agent_id`'s chat: the one on screen, else the one
    /// held for it; `None` when none is held.
    #[must_use]
    pub(crate) fn chat_messages_of(&self, agent_id: &str) -> Option<&VecDeque<Message>> {
        self.agent_chat(agent_id).map(|(messages, _)| messages)
    }

    /// `agent_id`'s messages and the reply streaming into them, on screen
    /// or held. `None` when no chat is held.
    pub(crate) fn agent_chat(&self, agent_id: &str) -> Option<(&VecDeque<Message>, &str)> {
        if agent_id == self.active_agent_id {
            return Some((&self.messages, &self.chat.streaming_content));
        }
        self.switching
            .views
            .get(agent_id)
            .map(|view| (&view.messages, view.streaming_content.as_str()))
    }

    /// `agent_id`'s todos and queue: the agent on screen's, else the ones
    /// kept for it, which outlive its chat being shed. `None` for an
    /// agent the UI has heard nothing of.
    #[must_use]
    pub(crate) fn hud_of(&self, agent_id: &str) -> Option<&Hud> {
        if agent_id == self.active_agent_id {
            return Some(&self.hud);
        }
        self.switching.views.get(agent_id).map(|view| &view.hud)
    }

    /// Every agent's todos and queue the UI holds, with the agent: the
    /// agent on screen's first, then the others' by their id.
    #[must_use]
    pub(crate) fn held_huds(&self) -> Vec<(&str, &Hud)> {
        let mut others: Vec<(&str, &Hud)> = (self.switching.views.iter())
            .filter(|(agent, _)| **agent != self.active_agent_id)
            .map(|(agent, view)| (agent.as_str(), &view.hud))
            .collect();
        others.sort_by_key(|(agent, _)| *agent);
        let mut held = vec![(self.active_agent_id.as_str(), &self.hud)];
        held.extend(others);
        held
    }

    /// [`Self::agent_chat`]'s messages, to change in a test.
    #[cfg(test)]
    pub(crate) fn agent_messages_mut(&mut self, agent_id: &str) -> Option<&mut VecDeque<Message>> {
        if agent_id == self.active_agent_id {
            return Some(&mut self.messages);
        }
        self.switching
            .views
            .get_mut(agent_id)
            .map(|view| &mut view.messages)
    }

    /// Exchange the chat on screen with `view`.
    fn swap_chat(&mut self, view: &mut AgentView) {
        mem::swap(&mut self.messages, &mut view.messages);
        mem::swap(
            &mut self.chat.streaming_content,
            &mut view.streaming_content,
        );
        mem::swap(&mut self.chat.early_policies, &mut view.early_policies);
        mem::swap(&mut self.status, &mut view.status);
        mem::swap(&mut self.ticks.processing_since, &mut view.processing_since);
        view.scroll = self.replace_chat_place(view.scroll);
        mem::swap(&mut self.chat.group_open, &mut view.group_open);
        mem::swap(&mut self.chat.records_open, &mut view.records_open);
        mem::swap(&mut self.chat.plan_open, &mut view.plan_open);
        mem::swap(&mut self.chat.chat_lines, &mut view.chat_lines);
        mem::swap(&mut self.pending.approvals, &mut view.pending_approvals);
        mem::swap(&mut self.hud, &mut view.hud);
        mem::swap(&mut self.switching.chat_loaded, &mut view.loaded);
        mem::swap(&mut self.switching.chat_wait, &mut view.waiting);
        mem::swap(&mut self.switching.chat_revealed_at, &mut view.revealed_at);
        mem::swap(&mut self.records.items, &mut view.records);
        mem::swap(&mut self.records.selected, &mut view.selected_record);
        mem::swap(&mut self.records.scroll, &mut view.records_scroll);
        mem::swap(&mut self.sandbox, &mut view.sandbox);
        mem::swap(&mut self.side.sandbox_scroll, &mut view.sandbox_scroll);
    }

    /// Have the chat on screen wait for its history when it doesn't hold
    /// it: nothing of it is drawn until the history arrives, so the panel
    /// never shows a partial or out-of-date chat that then jumps.
    pub(super) fn start_chat_loading(&mut self) {
        if !self.switching.chat_loaded {
            // Timed from the first frame that draws it waiting.
            self.switching.chat_wait = Some(ChatWait::Asked);
            self.switching.chat_revealed_at = None;
        }
    }

    /// The chat on screen holds its agent's history now. One that waited
    /// long enough to say it was loading fades in; one that waited less,
    /// or was shown all along, is shown as it is: fading in after a wait
    /// too short to see only holds it back.
    pub(super) fn reveal_chat(&mut self) {
        self.switching.chat_loaded = true;
        let waited = self.chat_loading_shown();
        self.switching.chat_wait = None;
        if waited {
            self.switching.chat_revealed_at = Some(Instant::now());
        }
    }

    /// Whether the chat on screen waits for its agent's history.
    #[must_use]
    pub const fn chat_loading(&self) -> bool {
        self.switching.chat_wait.is_some()
    }

    /// Whether the chat has waited long enough to say it is loading, so a
    /// quick load shows no message at all.
    #[must_use]
    pub fn chat_loading_shown(&self) -> bool {
        self.chat_loading_elapsed()
            .is_some_and(|waited| waited >= LOADING_DELAY)
    }

    /// How far the chat on screen has faded in since its history arrived,
    /// as of the frame being drawn ([`Self::frame_now`]), as milliseconds
    /// of [`super::run_log::FADE_IN`], while it still is.
    #[must_use]
    pub fn chat_fading(&self) -> Option<(usize, usize)> {
        fade_progress(self.switching.chat_revealed_at, self.frame_now())
    }

    /// Whether the chat on screen changes from frame to frame: it loads, or
    /// on CHAT it fades in, a machine boots or another thread colors code;
    /// or a clicked file link waits for the list of files, so it opens as
    /// soon as the list is made.
    #[must_use]
    pub fn chat_animating(&self) -> bool {
        // A chat waiting for its history spins on the terminal tab too.
        self.chat_loading()
            || self.finding_file()
            || self.chat_tab() == ChatTab::Chat
                && (self.chat_fading().is_some()
                    || self.chat_jumping()
                    || self.code_coloring()
                    || self.messages.iter().rev().any(Message::is_live_boot))
    }

    /// Whether the agent with hex id `agent_id` has a turn in flight.
    #[must_use]
    pub fn agent_busy(&self, agent_id: &str) -> bool {
        if agent_id == self.active_agent_id {
            is_busy(self.chat_state)
        } else {
            self.switching
                .views
                .get(agent_id)
                .is_some_and(|view| view.busy)
        }
    }

    /// Show the chat of `agent_id`, keeping the one on screen, and the tab
    /// the chat panel is on, for when its agent is shown again. Returns the
    /// tab the agent coming on screen was left on, CHAT for one never
    /// shown, or `None` when no chat was swapped: the agent is already on
    /// screen, or none was before it.
    pub(super) fn show_agent_chat(&mut self, agent_id: &str) -> Option<ChatTab> {
        let previous = mem::replace(&mut self.active_agent_id, agent_id.to_string());
        if previous == agent_id || previous.is_empty() {
            return None;
        }
        self.leave_queue_panel();
        let prompt = input_is_prompt_answer(self.chat_state);
        if prompt {
            self.trade_drafts_aside(&previous, agent_id);
        } else {
            self.swap_draft(&previous, agent_id);
        }
        let outgoing_partial = self.switching.reload_after_turn.take() == Some(previous.clone());
        let mut view = self.switching.views.remove(agent_id).unwrap_or_default();
        let busy = view.busy;
        let incoming_partial = view.shed && busy;
        let tab = mem::replace(&mut view.chat_tab, self.chat_tab());
        self.switching.list_places_due = view.list_places.replace(self.list_places());
        self.put_channel_chat_place_away();
        self.swap_chat(&mut view);
        self.keep_project_tree(&previous, &view.sandbox, view.sandbox_scroll);
        self.bring_project_tree(agent_id);
        view.busy = is_busy(self.chat_state);
        view.shed = outgoing_partial;
        self.note_left_screen(&previous);
        self.switching.views.insert(previous, view);
        self.switching.reload_after_turn = incoming_partial.then(|| agent_id.to_string());
        self.shed_views(None);
        if !prompt {
            self.chat_state = self.chat_state_for(busy);
        }
        self.close_detail();
        self.clear_selection();
        Some(tab)
    }

    /// Leave `agent_id` on chat tab `tab`: at once while it is on screen,
    /// else for when it comes back.
    pub(super) fn give_chat_tab_back(&mut self, agent_id: &str, tab: ChatTab) {
        if agent_id == self.active_agent_id {
            self.restore_chat_tab(tab);
        } else if let Some(view) = self.switching.views.get_mut(agent_id) {
            view.chat_tab = tab;
        }
    }

    /// Put the input's draft aside for `previous` and bring back the one
    /// `agent_id` was left with for the tab on screen, an empty input for
    /// an agent with none. Its draft of the other kind comes aside with
    /// it, for when the tab it was left on comes back (`chat_drafts`).
    /// Runs after a queue edit gave the input back its draft, so that
    /// draft is the one kept. A draft put aside while a prompt held the
    /// input (see [`input_is_prompt_answer`]) was never taken back, and
    /// still waits for its agent's next return.
    fn swap_draft(&mut self, previous: &str, agent_id: &str) {
        let kind = self.draft_kind();
        let outgoing = self.take_draft(String::new());
        self.input.aside.put(kind, outgoing);
        self.trade_drafts_aside(previous, agent_id);
        let incoming = self.input.aside.take(kind);
        self.restore_draft(incoming);
        self.swap_channel_picks(previous, agent_id);
        self.forget_draft_followers();
    }

    /// Keep the drafts aside for `previous` and bring `agent_id`'s aside,
    /// leaving the input as it is.
    fn trade_drafts_aside(&mut self, previous: &str, agent_id: &str) {
        let incoming = self.switching.drafts.remove(agent_id).unwrap_or_default();
        let outgoing = mem::replace(&mut self.input.aside, incoming);
        if !outgoing.is_empty() {
            self.switching.drafts.insert(previous.to_string(), outgoing);
        }
    }

    /// State of the chat swapped in, whose agent is `busy` or not. A turn
    /// waiting for an approval shows its prompt.
    fn chat_state_for(&self, busy: bool) -> AppState {
        if !self.pending.approvals.is_empty() {
            AppState::AwaitingApproval
        } else if busy {
            AppState::Processing
        } else {
            AppState::Idle
        }
    }
}
