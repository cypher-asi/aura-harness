//! Channels, an app of their own beside the agents: the agents panel's
//! CHANNELS tab lists them, the chat panel holds the open channel's
//! conversation and nothing else, and the right column is one panel with
//! the channel's MEMBERS, QUEUE, TASKS, INFO and HISTORY tabs.
//!
//! The agents panel's tab picks the app on screen (see `apps`). A channel
//! is open only while CHANNELS shows:
//!
//! - Leaving CHANNELS closes the open channel (telling the session,
//!   `CloseChannel`); the app the user goes to puts back its own agent.
//! - Coming to CHANNELS opens the channel that was open on leaving, if it
//!   is still listed, else the highlighted or first channel. So does a
//!   list arriving while CHANNELS shows with none open.
//! - The session putting on screen the coordinator of another listed
//!   channel (one just made, say) opens that channel.
//! - The session putting on screen an agent that is not a member of the
//!   open channel (a notification jumping to it, say) is the user going
//!   to that agent: the panel moves to PROJECTS (ARCHIVE for an archived
//!   agent) with it on screen. A member on screen keeps the channel open
//!   and shows its own chat (see `channel_member_chat`).
//!
//! The list's rows are the channels, then the search row's "+" (index
//! `channels.len()`), which the panel pins to its bottom row. Enter or a
//! click opens a channel, or starts a new one; the list stays on screen.
//!
//! Opening a channel is told to the session (`OpenChannel`), which puts
//! the coordinator on screen and sends the channel's posts. A channel
//! that drops out of `SetChannels` closes here without telling it: the
//! session already knows it is gone.
//!
//! The channel's chat is its coordinator's chat with the posts merged in,
//! but it is scrolled on its own: scrolling the coordinator in an agent
//! app leaves the channel where it was, and the other way round.
//!
//! While a channel is open the right column is one tall side panel with
//! only the channel's MEMBERS and QUEUE, then TASKS: every plan and task
//! in the channel's project, by every agent working there, then its INFO
//! and HISTORY (see [`App::side_maximized`]). A channel opens on the tab
//! last picked in one, MEMBERS at first. The user's own layout flags are
//! left alone, and the side tab shown before the channel opened comes
//! back when it closes, so leaving gives back exactly the layout there
//! was. With
//! CHANNELS showing and no channel open there is nothing to show beside
//! the list: the right column hides, and the chat asks for a channel to
//! be picked.

mod active;
mod addressing;
mod archive;
mod drag;
mod entry_modal;
mod entry_panel;
mod fold;
pub(crate) mod folds;
mod groups;
mod history;
mod info;
mod layout;
mod list;
mod member_card;
pub(crate) mod merge_card;
pub(crate) mod output_rows;
mod queue;
mod queue_menu;
mod queue_owner;
pub(crate) mod queue_rows;
mod rename;
mod rows;
mod runner_panel;
mod setups;
mod side;
mod welcome;

pub(crate) use entry_modal::LIVE_RUN_SCHEME;
pub(crate) use entry_panel::EntryPanel;
pub(crate) use history::{HistoryItem, HistoryKind, HISTORY_ROWS};
#[cfg(test)]
pub(crate) use history::{LandedMerge, PLANNER_GONE};
pub(crate) use info::InfoRepoSpot;
pub(crate) use member_card::{channel_member_label, channel_member_row_name, MemberCardSpot};
pub(crate) use merge_card::DeliveredTodo;
pub(crate) use output_rows::{OutputRows, RowsKey};
pub(crate) use queue::{
    entry_actions, EntryAction, QueueLink, CLEAR_HISTORY, ENTRY_TITLE, QUEUE_ROWS,
};
pub(crate) use rows::ChannelRow;
pub(crate) use runner_panel::RunnerPanel;
pub(crate) use side::CHANNEL_MEMBER_ROWS;
pub(crate) use welcome::ChannelWelcome;

use crate::app::scroll::ChatPlace;
use crate::app::wheel_views::WheelList;
use crate::app::{AgentsTab, App, ChatTab, SidePanelTab};
use crate::events::{ChannelPostView, ChannelSummary, MergeQueueView, UiEvent};
use ratatui::layout::Rect;
use std::collections::{HashMap, HashSet};

/// What the CHANNELS app knows about channels, and where it is in them.
#[derive(Debug, Default)]
pub(crate) struct ChannelState {
    /// Every channel that is not archived, in list order
    list: Vec<ChannelSummary>,
    /// Id of the open channel
    open: Option<String>,
    /// Posts of each channel, by `seq`, by channel id
    posts: HashMap<String, Vec<ChannelPostView>>,
    /// The user's `/plan` requests of each channel, by `seq`, by channel
    /// id: kept apart from `posts`, as the chat shows none of them and
    /// only HISTORY lists them
    plan_posts: HashMap<String, Vec<ChannelPostView>>,
    /// Highlighted row of the list; `list.len()` is the search row's "+"
    selected: usize,
    /// First visible row of the list
    pub(in crate::app) scroll: usize,
    /// Where the list's rows were drawn this frame
    rows_area: Option<Rect>,
    /// Where the search row's "+" was drawn this frame
    new_channel_area: Option<Rect>,
    /// Whether the session has yet to put a member of the open channel
    /// on screen. Opening a channel asks it for the coordinator, and
    /// until it comes the agent before it is still on screen; that agent
    /// is not a member, but it is not the user leaving either.
    awaiting_member: bool,
    /// Highlighted member of the MEMBERS side tab, an index into the open
    /// channel's members; always one that is shown
    member_selected: usize,
    /// First visible row of the MEMBERS side tab, among the members shown
    pub(in crate::app) member_scroll: usize,
    /// Members the user folded over their subagents, by id; every other
    /// member with subagents shows them under it (see `fold`)
    folded_members: HashSet<String>,
    /// Channels whose ACTIVE section is folded, by id. It starts open.
    active_folded: HashSet<String>,
    /// Channels whose ARCHIVED section is open, by id. It starts folded.
    archive_open: HashSet<String>,
    /// Where the MEMBERS side tab's rows were drawn this frame
    member_rows_area: Option<Rect>,
    /// The INFO side tab: its scroll and where its headings are
    info: info::InfoState,
    /// Which day groups and INFO sections each channel has folded
    folds: folds::SectionFolds,
    /// The merge queue of each channel's repo, by channel id
    merge_queues: HashMap<String, MergeQueueView>,
    /// Each run's output for the merge runner panel, by channel id
    runner_logs: HashMap<String, crate::events::MergeRunnerLogs>,
    /// The wrapped rows of the run shown by the merge over the chat
    output_rows: output_rows::OutputRows,
    /// The QUEUE side tab: where it is, and what it drew
    queue: queue::QueueState,
    /// What the merge over the chat drew, for the pointer and the clock
    entry_marks: entry_panel::EntryMarks,
    /// The entry the details modal shows, while it is open
    entry_modal: Option<entry_modal::EntryModal>,
    /// The HISTORY side tab: where it is, and its summaries
    history: history::HistoryState,
    /// A channel row or group heading pressed or dragged in the list
    drag: Option<drag::ChannelDrag>,
    /// The order the user dragged the list into, by id; every list that
    /// arrives is shown in it, channels it does not know last
    saved_order: Vec<String>,
    /// The user's groups of channels (see `groups`)
    groups: groups::ChannelGroups,
    /// The list's rows: its channels in their sections, and each group's
    /// gap and heading (see `rows`)
    rows: Vec<ChannelRow>,
    /// New channels whose repos the session is setting up (see `setups`)
    setups: Vec<crate::events::ChannelSetupView>,
    /// What a channel's slug must hold to have a row, while the list's
    /// search filters it (see `rows`)
    filter: Option<String>,
    /// The group whose name is being typed in its heading (see `rename`)
    renaming: Option<rename::GroupRename>,
    /// The side tab shown before the channel opened, shown again when it
    /// closes
    side_tab_before: Option<SidePanelTab>,
    /// The side tab last picked while a channel was open: every channel
    /// opens on it (see `side`)
    side_tab_picked: Option<SidePanelTab>,
    /// Where the chat of each channel not on screen was left scrolled, by
    /// channel id
    chat_places: HashMap<String, ChatPlace>,
    /// The channel whose chat is on screen, and where its coordinator's
    /// own chat was scrolled, given back when the channel's chat leaves
    /// the screen
    chat_shown: Option<(String, ChatPlace)>,
}

impl ChannelState {
    fn find(&self, id: &str) -> Option<&ChannelSummary> {
        self.list.iter().find(|channel| channel.id == id)
    }

    fn open_channel(&self) -> Option<&ChannelSummary> {
        self.open.as_deref().and_then(|id| self.find(id))
    }

    /// The open channel, when `agent_id` is its coordinator.
    pub(in crate::app) fn coordinated_by(&self, agent_id: &str) -> Option<&ChannelSummary> {
        self.open_channel()
            .filter(|channel| channel.coordinator_id == agent_id)
    }

    /// Id of the project of the channel `agent_id` coordinates or works in.
    pub(in crate::app) fn project_of(&self, agent_id: &str) -> Option<&str> {
        self.list
            .iter()
            .find(|channel| is_member(channel, agent_id))
            .and_then(|channel| channel.project.as_ref())
            .map(|project| project.id.as_str())
    }

    /// Posts of the open channel, oldest first, when `agent_id` is its
    /// coordinator: its chat shows them. Empty otherwise.
    pub(in crate::app) fn coordinator_posts(&self, agent_id: &str) -> &[ChannelPostView] {
        self.coordinated_by(agent_id)
            .and_then(|channel| self.posts.get(&channel.id))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether `agent_id` is the open channel's coordinator or one of its
    /// members. `false` with no channel open.
    fn is_open_member(&self, agent_id: &str) -> bool {
        self.open_channel()
            .is_some_and(|channel| is_member(channel, agent_id))
    }

    /// Members of the open channel: none with no channel open.
    fn members(&self) -> &[crate::events::AgentSummary] {
        self.open_channel()
            .map_or(&[], |channel| channel.members.as_slice())
    }

    /// The open channel's MEMBERS rows: the ACTIVE header, then the
    /// members shown while that section is open, then its ARCHIVED rows
    /// (see `archive`).
    fn shown_members(&self) -> Vec<usize> {
        let mut shown = vec![archive::ACTIVE_HEADER];
        if self.active_open() {
            shown.extend(fold::shown_members(self.members(), &self.folded_members));
        }
        shown.extend(self.archive_rows());
        shown
    }

    /// Whether the open channel's ACTIVE section is open. It is, with no
    /// channel open.
    pub(super) fn active_open(&self) -> bool {
        self.open
            .as_ref()
            .is_none_or(|id| !self.active_folded.contains(id))
    }

    fn set_selected(&mut self, row: usize) {
        self.selected = row.min(self.rows.len());
    }

    /// Highlight member `index` (clamped), or the folded member it is
    /// hidden under; past the members, an archived one, the first for
    /// the ARCHIVED header. The header of ACTIVE is not a member.
    fn set_member_selected(&mut self, index: usize) {
        if index == archive::ACTIVE_HEADER {
            return;
        }
        let members = self.members();
        let archived = self.archived_members().len();
        self.member_selected = if index >= members.len() && archived > 0 {
            let first = members.len() + 1;
            index.clamp(first, first + archived - 1)
        } else {
            let index = index.min(members.len().saturating_sub(1));
            fold::shown_member_of(members, &self.folded_members, index)
        };
    }

    /// Where the views were drawn is only good for the frame that drew
    /// them; switching views drops it so a click cannot hit the old one.
    fn forget_areas(&mut self) {
        self.rows_area = None;
        self.new_channel_area = None;
        self.member_rows_area = None;
        self.queue.forget_area();
        self.history.forget_area();
    }

    /// Posts of channel `channel_id`, oldest first.
    fn posts_of(&self, channel_id: &str) -> &[ChannelPostView] {
        self.posts.get(channel_id).map_or(&[], Vec::as_slice)
    }

    /// The user's `/plan` requests in channel `channel_id`, by `seq`.
    fn plan_posts_of(&self, channel_id: &str) -> &[ChannelPostView] {
        self.plan_posts.get(channel_id).map_or(&[], Vec::as_slice)
    }
}

/// Whether `agent_id` is `channel`'s coordinator or one of its members,
/// archived or not.
fn is_member(channel: &ChannelSummary, agent_id: &str) -> bool {
    channel.coordinator_id == agent_id
        || (channel.members.iter())
            .chain(&channel.archived_members)
            .any(|m| m.id == agent_id)
}

impl App {
    /// Every channel that is not archived, in list order.
    #[must_use]
    pub(crate) fn channels(&self) -> &[ChannelSummary] {
        &self.channels.list
    }

    /// The open channel, if any.
    #[must_use]
    pub(crate) fn open_channel(&self) -> Option<&ChannelSummary> {
        self.channels.open_channel()
    }

    /// Row of the list the open channel is on, unless its group is
    /// folded.
    #[must_use]
    pub(crate) fn open_channel_row(&self) -> Option<usize> {
        let open = self.channels.open.as_deref()?;
        self.channels.row_of_channel(open)
    }

    /// The open channel, while the chat shows its coordinator.
    #[must_use]
    pub(crate) fn coordinated_channel(&self) -> Option<&ChannelSummary> {
        self.channels.coordinated_by(&self.active_agent_id)
    }

    /// Whether the channel app is on screen: the agents panel shows
    /// CHANNELS, so the chat and the right column are the channels'.
    #[must_use]
    pub(crate) const fn channel_app(&self) -> bool {
        matches!(self.agents_tab, AgentsTab::Channels)
    }

    /// Whether a channel is open. Only a listed channel is opened, and
    /// one that drops out of the list closes, so this agrees with
    /// [`Self::open_channel`].
    #[must_use]
    pub(crate) const fn channel_open(&self) -> bool {
        self.channels.open.is_some()
    }

    /// Posts of channel `id`, oldest first.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the chat reads them through `coordinator_posts`")
    )]
    #[must_use]
    pub(crate) fn channel_posts(&self, id: &str) -> &[ChannelPostView] {
        self.channels.posts.get(id).map_or(&[], Vec::as_slice)
    }

    /// The user left the channel app for another tab, which remembered
    /// the open channel: close it. The agent that was on screen before
    /// gets its chat tab back from `switch_app`.
    pub(in crate::app) fn leave_channel_app(&mut self) {
        self.finish_group_rename(true);
        self.close_channel();
    }

    /// The channel open when the user last left CHANNELS, if it is still
    /// listed.
    pub(in crate::app) fn channel_to_reopen(&self) -> Option<String> {
        self.apps
            .channel
            .clone()
            .filter(|id| self.channels.find(id).is_some())
    }

    /// The channel CHANNELS opens on coming to it: the one it was left
    /// on, else the highlighted one, else the first.
    pub(in crate::app) fn channel_to_show(&self) -> Option<String> {
        let state = &self.channels;
        self.channel_to_reopen()
            .or_else(|| state.channel_on_row(state.selected).map(|c| c.id.clone()))
            .or_else(|| state.list.first().map(|c| c.id.clone()))
    }

    /// Put CHAT on the chat panel, with nothing covering it.
    pub(in crate::app) fn show_channel_chat(&mut self) {
        self.close_detail();
        if self.chat_tab() != ChatTab::Chat {
            self.show_chat_tab(ChatTab::Chat);
        }
    }

    /// Open the listed channel `id` in the channel app and tell the
    /// session. A channel that is not listed, or is open already, is
    /// left as it is. Public for a front end's tests, which open a
    /// channel's chat as a click on its row would.
    #[doc(hidden)]
    pub fn open_channel_by_id(&mut self, id: &str) {
        let Some(index) = self.channels.list.iter().position(|c| c.id == id) else {
            return;
        };
        if self.channels.open.as_deref() == Some(id) {
            return;
        }
        self.switch_app(AgentsTab::Channels);
        if self.channels.open.is_none() {
            self.channels.side_tab_before = Some(self.side.tab);
        }
        self.channels.open = Some(id.to_string());
        self.close_runner_panel_unless(Some(id));
        if self.apps.channel.as_deref() != Some(id) {
            self.channels.member_selected = 0;
            self.channels.member_scroll = 0;
            self.channels.info.reset();
            self.channels.queue.reset();
            self.channels.history.reset();
            self.panels.wheel.release(WheelList::ChannelHistory);
            self.panels.wheel.release(WheelList::ChannelMembers);
            self.panels.wheel.release(WheelList::ChannelQueue);
        }
        self.apps.channel = Some(id.to_string());
        if let Some(row) = self.channels.row_of_channel(id) {
            self.channels.selected = row;
        }
        self.channels.forget_areas();
        self.show_side_tab(self.channels.side_tab_to_open());
        self.refresh_side_scope();
        self.show_channel_chat();
        // The coordinator comes on screen now, as a listed agent does when
        // clicked, rather than once the session answers: until then the
        // chat would show the agent before it under the channel's title.
        // Its chat shows at once when held, else waits blank for its
        // history and fades in. The request goes out before `OpenChannel`,
        // so the session has made it active by then and does not load it
        // a second time.
        let coordinator = self.channels.list[index].coordinator_id.clone();
        let switched = !coordinator.is_empty() && self.switch_on_screen(&coordinator);
        self.sync_channel_chat_place();
        self.channels.awaiting_member =
            !switched && !self.channels.is_open_member(&self.active_agent_id);
        self.try_send_event(UiEvent::OpenChannel(id.to_string()));
    }

    /// Close the open channel and tell the session.
    pub(crate) fn close_channel(&mut self) {
        if self.channels.open.take().is_none() {
            return;
        }
        self.left_channel();
        self.try_send_event(UiEvent::CloseChannel);
    }

    /// Undo what opening the channel did to the panels, now that
    /// `channels.open` is `None`: show the side tab there was before it,
    /// and TASKS lists the side panel's scope again.
    fn left_channel(&mut self) {
        self.close_runner_panel_unless(None);
        // SWARM is the channel's: CHAT is back in its place.
        if self.chat_tab() == ChatTab::Swarm {
            self.show_chat_tab(ChatTab::Chat);
        }
        self.channels.forget_areas();
        self.channels.awaiting_member = false;
        self.sync_channel_chat_place();
        let before = self.channels.side_tab_before.take().unwrap_or_default();
        self.show_side_tab(before);
        self.refresh_side_scope();
    }

    /// Scroll the chat on screen where what it shows was left: the open
    /// channel's chat where the channel was, its coordinator's own chat
    /// where the coordinator was. Called wherever a channel opens or
    /// closes and an agent comes on screen; the two change places only
    /// when the chat turns from one to the other.
    pub(in crate::app) fn sync_channel_chat_place(&mut self) {
        let shown = self.coordinated_channel().map(|channel| channel.id.clone());
        if self.channels.chat_shown.as_ref().map(|(id, _)| id) == shown.as_ref() {
            return;
        }
        self.put_channel_chat_place_away();
        if let Some(id) = shown {
            let place = self.channels.chat_places.remove(&id).unwrap_or_default();
            let own = self.replace_chat_place(place);
            self.channels.chat_shown = Some((id, own));
        }
    }

    /// Keep where the channel's chat on screen was scrolled, and give its
    /// coordinator's chat back its own scroll: as the channel closes, and
    /// before the coordinator leaves the screen, so the chat kept for it
    /// holds its own.
    pub(in crate::app) fn put_channel_chat_place_away(&mut self) {
        if let Some((id, own)) = self.channels.chat_shown.take() {
            let place = self.replace_chat_place(own);
            self.channels.chat_places.insert(id, place);
        }
    }
}
