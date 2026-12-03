//! The Kernel panel's INBOX tab: the messages agents of the run on screen
//! sent each other, grouped into threads the way an email subject groups
//! mail.
//!
//! Messages come one at a time with [`UiCommand::AddMail`], for every
//! agent, and are kept here whichever agent is on screen. The tab lists
//! the threads with a message from or to an agent of the run on screen
//! (the agents of its MEMBERS tab), the most recently active first; an
//! unfolded thread lists its messages under it in the order they were
//! sent. A thread is unread while it has a message newer than the newest
//! one it had when it was last opened.
//!
//! A thread's subject is its first message's, until the title model
//! names it with [`UiCommand::SetThreadSubject`]. That name may come
//! before the first message does, so it is kept until the cap drops the
//! thread's messages.
//!
//! [`UiCommand::AddMail`]: crate::events::UiCommand::AddMail
//! [`UiCommand::SetThreadSubject`]: crate::events::UiCommand::SetThreadSubject

mod store;
mod thread;

use crate::app::wheel_views::WheelList;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};

use super::context_menu::{MenuItem, MenuTarget, RowMenu};
use super::{contains, App, RecordsTab};
use crate::events::MailView;
use ratatui::layout::Rect;

/// Messages kept, across every agent; the oldest go first.
const MAX_MAIL: usize = 2000;

/// Characters of a message kept for its row's preview.
const PREVIEW_CHARS: usize = 200;

/// One row of the INBOX tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxRow {
    /// A conversation, folded or unfolded.
    Thread {
        thread_id: String,
        subject: String,
        /// Messages in the thread
        count: usize,
        /// `Lead ↔ scout` when both wrote, `Lead → scout` when one did,
        /// the names joined by commas when more than two took part
        participants: String,
        /// When its newest message was sent, in Unix milliseconds
        last_ms: u64,
        /// Whether it has a message newer than when it was last opened
        unread: bool,
        /// Whether its messages are listed under it
        expanded: bool,
    },
    /// A message of an unfolded thread.
    Message {
        thread_id: String,
        message_id: u64,
        from_name: String,
        to_name: String,
        /// The text on one line, cut short
        preview: String,
        /// When it was sent, in Unix milliseconds
        sent_ms: u64,
        /// Whether it answers a message the recipient sent
        reply: bool,
    },
}

impl InboxRow {
    /// The thread the row is, or belongs to.
    #[must_use]
    pub fn thread_id(&self) -> &str {
        match self {
            Self::Thread { thread_id, .. } | Self::Message { thread_id, .. } => thread_id,
        }
    }

    /// What stays the same about the row across rebuilds, to keep the
    /// highlight on it.
    fn identity(&self) -> RowIdentity {
        match self {
            Self::Thread { thread_id, .. } => RowIdentity::Thread(thread_id.clone()),
            Self::Message { message_id, .. } => RowIdentity::Message(*message_id),
        }
    }

    /// Whether this is the row `identity` names.
    fn is(&self, identity: &RowIdentity) -> bool {
        match (self, identity) {
            (Self::Thread { thread_id, .. }, RowIdentity::Thread(id)) => thread_id == id,
            (Self::Message { message_id, .. }, RowIdentity::Message(id)) => message_id == id,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RowIdentity {
    Thread(String),
    Message(u64),
}

/// The INBOX rows listed for the run on screen, and the highlighted one.
#[derive(Debug, Default)]
struct Listed {
    rows: Vec<InboxRow>,
    selected: usize,
}

/// State of the INBOX tab.
#[derive(Debug, Default)]
pub(crate) struct Inbox {
    /// Every message kept, in the order they came
    pub(in crate::app) messages: VecDeque<MailView>,
    /// Threads whose messages are listed under them
    expanded: HashSet<String>,
    /// Newest message id of each thread when it was last opened
    read: HashMap<String, u64>,
    /// Subject the title model wrote for each thread, in place of its
    /// first message's
    subjects: HashMap<String, String>,
    /// Rows listed for the run on screen, listed again only when next
    /// wanted after what they show changed: mail can come many times a
    /// frame, and the rows are wanted only while the tab is drawn or used
    listed: OnceCell<Listed>,
    /// The highlighted row's place and the row, when the rows were last
    /// dropped to be listed again
    highlight: (usize, Option<RowIdentity>),
    /// First row on screen
    pub(in crate::app) scroll: usize,
    /// Wrapped row of each message header the open thread view drew last
    /// frame, counted from the top of its content, to map clicks
    thread_headers: Vec<(usize, u64)>,
}

/// A thread shown over the chat panel (`DetailView::Thread`): its
/// messages stacked in the order they were sent, each folded to one line
/// or unfolded to its whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadView {
    /// The thread shown
    pub thread_id: String,
    /// Its subject, for the header
    pub subject: String,
    /// Ids of the messages shown whole; the rest show one line
    pub unfolded: HashSet<u64>,
    /// Id of the highlighted message, which `n`/`p` move and Enter folds
    pub selected: Option<u64>,
}

impl App {
    /// A row of the INBOX or MEMORY tab under the pointer.
    pub(in crate::app) fn hovered_inbox_or_memory(
        &self,
        column: u16,
        row: u16,
    ) -> Option<super::HoverTarget> {
        if let Some(index) = self.inbox_row_at(column, row) {
            return Some(super::HoverTarget::InboxRow(index));
        }
        if self.records.tab == RecordsTab::Memory {
            return self.memory_hover_at(column, row);
        }
        None
    }

    /// Rows of the INBOX tab: the threads of the run on screen, the most
    /// recently active first, each unfolded one followed by its messages.
    #[must_use]
    pub fn inbox_rows(&self) -> &[InboxRow] {
        &self.inbox_listed().rows
    }

    /// Highlighted row of the INBOX tab.
    #[must_use]
    pub fn selected_inbox_row(&self) -> usize {
        self.inbox_listed().selected
    }

    /// Unread threads and all threads the INBOX tab lists, for its header.
    #[must_use]
    pub fn inbox_header_counts(&self) -> (usize, usize) {
        self.inbox_rows()
            .iter()
            .fold((0, 0), |(unread, threads), row| match row {
                InboxRow::Thread { unread: true, .. } => (unread + 1, threads + 1),
                InboxRow::Thread { .. } => (unread, threads + 1),
                InboxRow::Message { .. } => (unread, threads),
            })
    }

    /// Keep the highlighted row inside a list `visible_rows` tall,
    /// returning the first row to show.
    pub fn sync_inbox_scroll(&mut self, visible_rows: usize) -> usize {
        let listed = self.inbox_listed();
        let (selected, total) = (listed.selected, listed.rows.len());
        self.inbox.scroll = self.panels.wheel.place(
            WheelList::Inbox,
            (self.inbox.scroll, selected),
            (visible_rows, total),
        );
        self.inbox.scroll
    }

    /// Record where the INBOX rows were drawn this frame and which row is
    /// at the top.
    pub fn set_inbox_rows_area(&mut self, area: Rect, scroll: usize) {
        self.areas.inbox_rows = Some(area);
        self.areas.inbox_scroll = scroll;
    }

    pub(super) fn inbox_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .inbox_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.areas.inbox_scroll + usize::from(row - rows.y);
        (index < self.inbox_rows().len()).then_some(index)
    }

    /// Show the Kernel panel's INBOX tab, as `/inbox` does.
    /// CHANNELS has no Kernel panel, nor does BENCH but on an agent of a
    /// benchmark, so there this only says so: changing the layout flags
    /// here would leave a different layout behind when the user goes back
    /// to the agents.
    pub(super) fn show_inbox(&mut self) {
        if self.agent_panels_hidden() {
            self.notify_no_agent_panels();
            return;
        }
        self.reveal_column_panel(crate::app::side_column::ColumnPanel::Records);
        self.panels.side_expanded = false;
        self.show_records_tab(RecordsTab::Inbox);
    }

    /// File a message sent between agents under its thread. A message of
    /// the thread on screen shows unfolded at its bottom, already read.
    pub(super) fn add_mail(&mut self, mail: MailView) {
        let (id, thread_id) = (mail.id, mail.thread_id.clone());
        self.inbox.add(mail);
        if let Some(view) = self
            .thread_view_mut()
            .filter(|view| view.thread_id == thread_id)
        {
            view.unfolded.insert(id);
            self.mark_thread_read(&thread_id);
        }
        self.refresh_inbox();
    }

    /// Name `thread_id` with the subject the title model wrote, in the
    /// INBOX tab and in its thread view when that is open. A blank one is
    /// ignored, keeping whatever subject the thread showed.
    pub(super) fn set_thread_subject(&mut self, thread_id: String, subject: &str) {
        let subject = subject.trim();
        if subject.is_empty() {
            return;
        }
        if let Some(view) = self
            .thread_view_mut()
            .filter(|view| view.thread_id == thread_id)
        {
            view.subject = subject.to_string();
        }
        self.inbox.subjects.insert(thread_id, subject.to_string());
        self.refresh_inbox();
    }

    /// List the threads of the run on screen again when next drawn or
    /// used, after the mail, the members or the agent on screen changed.
    pub(super) fn refresh_inbox(&mut self) {
        self.inbox.mark_stale();
    }

    /// The INBOX rows, listed again first when what they show changed.
    fn inbox_listed(&self) -> &Listed {
        self.inbox.listed(|| {
            if self.active_agent_id.is_empty() {
                return None;
            }
            let members = self.members.rows().iter();
            let agents = members.map(|member| member.agent_id.as_str());
            Some(agents.chain([self.active_agent_id.as_str()]).collect())
        })
    }

    /// Highlight row `index` of the INBOX tab.
    fn select_inbox_row(&mut self, index: usize) {
        // The highlight moves on the rows as listed now.
        self.inbox_listed();
        self.inbox.select(index);
    }

    /// Click on row `index` of the INBOX tab: highlight it and open it.
    pub(super) fn click_inbox_row(&mut self, index: usize) {
        self.select_inbox_row(index);
        self.open_selected_inbox_row();
    }

    /// The highlighted row of the INBOX tab, if it lists any.
    fn selected_inbox(&self) -> Option<&InboxRow> {
        let listed = self.inbox_listed();
        listed.rows.get(listed.selected)
    }

    /// The menu of the INBOX row at a screen cell, highlighting it: fold
    /// or unfold its thread.
    pub(in crate::app) fn thread_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let index = self.inbox_row_at(column, row)?;
        self.select_inbox_row(index);
        let thread_id = self.selected_inbox()?.thread_id().to_string();
        Some((MenuTarget::Thread(thread_id), vec![MenuItem::Fold]))
    }

    /// Whether thread `thread_id` lists its messages under it.
    pub(in crate::app) fn thread_unfolded(&self, thread_id: &str) -> bool {
        self.inbox.expanded.contains(thread_id)
    }

    /// Fold thread `thread_id`'s messages under its row, or unfold them.
    /// The highlight goes to the thread's row, which stays listed.
    pub(in crate::app) fn toggle_thread(&mut self, thread_id: &str) {
        if !self.inbox.expanded.remove(thread_id) {
            self.inbox.expanded.insert(thread_id.to_string());
        }
        self.refresh_inbox();
        let thread_row = self.inbox_rows().iter().position(
            |row| matches!(row, InboxRow::Thread { thread_id: id, .. } if id == thread_id),
        );
        if let Some(index) = thread_row {
            self.select_inbox_row(index);
        }
    }

    fn open_selected_inbox_row(&mut self) {
        let Some(row) = self.selected_inbox() else {
            return;
        };
        let (thread_id, message) = match row {
            InboxRow::Thread { thread_id, .. } => (thread_id.clone(), None),
            InboxRow::Message {
                thread_id,
                message_id,
                ..
            } => (thread_id.clone(), Some(*message_id)),
        };
        self.open_thread(thread_id, message);
    }
}

#[cfg(test)]
mod tests;
