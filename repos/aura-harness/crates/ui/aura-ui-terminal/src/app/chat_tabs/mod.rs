//! The chat panel's tabs: the conversation, the terminal that runs the
//! session's shell commands, an open channel's swarm, the graph of what
//! the agent and the agents it spawned did, the same work over time, or
//! the run log of the agent and the agents below it. Each agent keeps the tab it was left on (see
//! `agent_views`).

use super::flow::FlowMode;
use super::{tab_at, tab_bar::TabLayout, App, HoverTarget};
use ratatui::layout::Rect;

/// Tabs an open channel draws: the conversation, the terminal that runs
/// a shell command, and the channel's swarm. The project's other chat
/// tabs stay away, and SWARM is the channel's alone.
const CHANNEL_CHAT_TABS: [ChatTab; 3] = [ChatTab::Chat, ChatTab::Terminal, ChatTab::Swarm];

/// Tabs a channel member's own chat draws: its conversation and the
/// terminal. The swarm is the channel's, so it stays on the channel's bar.
const MEMBER_CHAT_TABS: [ChatTab; 2] = [ChatTab::Chat, ChatTab::Terminal];

/// Views of the chat panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatTab {
    /// The conversation with the active agent.
    #[default]
    Chat,
    /// Shell commands run this session; the input line runs commands.
    Terminal,
    /// The flow between the active agent and the agents it spawned, from
    /// the kernel record.
    Graph,
    /// The same flow as a timeline: an agent a row, its turns as bars.
    Time,
    /// The run log of the agent on screen and of every agent below it,
    /// and where it is stored.
    Log,
    /// An open channel's swarm: its agents, its merge runner and main,
    /// as a tree the work flows up (`app::swarm`).
    Swarm,
}

impl ChatTab {
    pub const ALL: [Self; 5] = [
        Self::Chat,
        Self::Terminal,
        Self::Graph,
        Self::Time,
        Self::Log,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "CHAT",
            Self::Terminal => "TERMINAL",
            Self::Graph => "GRAPH",
            Self::Time => "TIME",
            Self::Log => "LOG",
            Self::Swarm => "SWARM",
        }
    }

    /// Label for header bars too narrow for `label`.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Chat => "CHT",
            Self::Terminal => "TRM",
            Self::Graph => "GRP",
            Self::Time => "TIM",
            Self::Log => "LOG",
            Self::Swarm => "SWM",
        }
    }

    /// Whether the tab keeps the input box away under the chat panel, so
    /// the panel runs down to the footer: TERMINAL, whose prompt follows
    /// its output in the body, and SWARM, which has nothing to type into.
    /// The one place both front ends ask, so the two minimize alike.
    #[must_use]
    pub const fn minimizes_input(self) -> bool {
        matches!(self, Self::Terminal | Self::Swarm)
    }

    /// The tabs' cells in a header bar `width` columns wide, as drawn and
    /// as clicks are mapped back.
    #[must_use]
    pub fn layout(width: u16) -> TabLayout<Self> {
        TabLayout::new(Self::ALL, Self::label, Self::short_label, width)
    }
}

impl App {
    /// Which view the chat panel shows.
    #[must_use]
    pub const fn chat_tab(&self) -> ChatTab {
        if self.flow.is_open() {
            match self.flow.mode() {
                FlowMode::Canvas => ChatTab::Graph,
                FlowMode::Timeline => ChatTab::Time,
            }
        } else if self.swarm.is_open() {
            ChatTab::Swarm
        } else if self.log.is_open() {
            ChatTab::Log
        } else if self.terminal_mode {
            ChatTab::Terminal
        } else {
            ChatTab::Chat
        }
    }

    /// Record where the chat panel's header bar was drawn this frame.
    pub fn set_chat_tabs_area(&mut self, area: Rect) {
        self.areas.chat_tabs = Some(area);
    }

    /// Make `tab` the chat panel's view, with its own input history and
    /// draft: TERMINAL keeps the command typed there, the other tabs the
    /// message (`chat_drafts`). The flow's mode, GRAPH's or TIME's, is
    /// the caller's to set: showing TIME moves its timeline to the
    /// selected card, coming back on it does not.
    fn set_chat_tab(&mut self, tab: ChatTab) {
        self.switch_draft_kind(tab);
        self.terminal_mode = tab == ChatTab::Terminal;
        self.flow
            .set_open(matches!(tab, ChatTab::Graph | ChatTab::Time));
        self.log.set_open(tab == ChatTab::Log);
        self.swarm.set_open(tab == ChatTab::Swarm);
        self.history().reset();
    }

    /// Show `tab`. The conversation and the terminal open at their bottom
    /// with their own input history; the graph and the timeline ask for
    /// the flow of the agent on screen, unless the other has it, and the
    /// log for the agent's. A tab the bar does not show
    /// ([`Self::shown_chat_tabs`]) is not shown: an open channel has CHAT
    /// and TERMINAL, and BENCH, but for an agent of a benchmark, has only
    /// CHAT.
    pub(super) fn show_chat_tab(&mut self, tab: ChatTab) {
        if self.refuses_chat_tab(tab) {
            return;
        }
        let flow_was_open = self.flow.is_open();
        self.set_chat_tab(tab);
        self.clear_selection();
        self.scroll_chat_to_bottom();
        match tab {
            ChatTab::Graph | ChatTab::Time => {
                let mode = if tab == ChatTab::Time {
                    FlowMode::Timeline
                } else {
                    FlowMode::Canvas
                };
                if self.flow.agent_id() == self.active_agent_id {
                    self.flow.set_mode(mode);
                } else {
                    // The flow on hand is another agent's, put away just below: its
                    // timeline keeps its own selection for when that agent comes back.
                    self.flow.restore_mode(mode);
                }
                if !flow_was_open {
                    self.request_flow();
                }
            }
            ChatTab::Log => self.request_log(),
            ChatTab::Chat | ChatTab::Terminal | ChatTab::Swarm => {}
        }
    }

    /// Put the chat panel back on `tab`, the one the agent coming on
    /// screen was left on. Unlike [`Self::show_chat_tab`], it neither
    /// scrolls the chat to its bottom nor moves the timeline's selection,
    /// and it asks for nothing: the switch asks for what the tab shows of
    /// the new agent. The input comes back with the agent's draft for this
    /// tab, its command on TERMINAL and its message elsewhere, so Enter
    /// does with it what it did when it was typed. A tab the bar does not
    /// show ([`Self::shown_chat_tabs`]) stays put away.
    pub(super) fn restore_chat_tab(&mut self, tab: ChatTab) {
        if tab == self.chat_tab() || self.refuses_chat_tab(tab) {
            return;
        }
        self.set_chat_tab(tab);
        match tab {
            ChatTab::Graph => self.flow.restore_mode(FlowMode::Canvas),
            ChatTab::Time => self.flow.restore_mode(FlowMode::Timeline),
            ChatTab::Chat | ChatTab::Terminal | ChatTab::Log | ChatTab::Swarm => {}
        }
    }

    /// Show the tab after the open one, or the one before it, wrapping
    /// around the tabs the bar shows.
    pub(super) fn shift_chat_tab(&mut self, forward: bool) {
        let shown = self.shown_chat_tabs();
        if shown.is_empty() {
            return;
        }
        let index = shown
            .iter()
            .position(|tab| *tab == self.chat_tab())
            .unwrap_or(0);
        let len = shown.len();
        let next = if forward {
            (index + 1) % len
        } else {
            (index + len - 1) % len
        };
        self.show_chat_tab(shown[next]);
    }

    /// Clicking a tab of the chat panel shows it. Returns whether the click
    /// was on the tab bar.
    pub(super) fn click_chat_tabs(&mut self, column: u16, row: u16) -> bool {
        let Some(tab) = self.chat_tab_at(column, row) else {
            return false;
        };
        if tab != self.chat_tab() {
            self.show_chat_tab(tab);
        }
        true
    }

    fn chat_tab_at(&self, column: u16, row: u16) -> Option<ChatTab> {
        tab_at(self.areas.chat_tabs, column, row, |width| {
            self.chat_tab_layout(width)
        })
    }

    /// The chat panel's tabs in a header bar `width` columns wide.
    /// An open channel keeps its title in the info cell beside CHAT,
    /// TERMINAL and SWARM. Where the bar shows only CHAT ([`Self::shown_chat_tabs`]),
    /// it has no tabs and may show a title instead ([`Self::app_chat_title`]).
    #[must_use]
    pub(crate) fn chat_tab_layout(&self, width: u16) -> TabLayout<ChatTab> {
        if self.channel_app() && self.channel_open() && self.member_chat().is_some() {
            TabLayout::with_info_kept(
                MEMBER_CHAT_TABS,
                ChatTab::label,
                ChatTab::short_label,
                width,
            )
        } else if self.channel_app() && self.channel_open() {
            TabLayout::with_info_kept(
                CHANNEL_CHAT_TABS,
                ChatTab::label,
                ChatTab::short_label,
                width,
            )
        } else if self.shown_chat_tabs().is_empty() {
            TabLayout::new([], ChatTab::label, ChatTab::short_label, width)
        } else {
            ChatTab::layout(width)
        }
    }

    /// CHAT always, and the other tabs the bar draws. An open channel runs
    /// shell commands, so it keeps TERMINAL, and shows its swarm on SWARM;
    /// GRAPH, TIME and LOG stay with the project. An app with no agent tabs, or nothing open, draws none.
    fn shown_chat_tabs(&self) -> &'static [ChatTab] {
        if self.channel_app() && self.channel_open() && self.member_chat().is_some() {
            &MEMBER_CHAT_TABS
        } else if self.channel_app() && self.channel_open() {
            &CHANNEL_CHAT_TABS
        } else if self.chat_only() || self.app_empty() {
            &[]
        } else {
            &ChatTab::ALL
        }
    }

    /// Whether `tab` is one the bar does not show. CHAT is always shown,
    /// including where the bar has no other tabs.
    fn refuses_chat_tab(&self, tab: ChatTab) -> bool {
        tab != ChatTab::Chat && !self.shown_chat_tabs().contains(&tab)
    }

    /// The chat panel's tab under the pointer.
    pub(super) fn hovered_chat_tab(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.chat_tab_at(column, row).map(HoverTarget::ChatTab)
    }
}

#[cfg(test)]
mod tests;
