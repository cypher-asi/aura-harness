//! A QUEUE entry's details in the app's standard dialog
//! ([`Dialog::MergeEntry`]): a click on an entry's branch, on QUEUE or on
//! a queue link anywhere, opens it in the model picker's box, centred,
//! with a close button; Esc, the close button or a press off the box
//! close it, as they close every dialog. It is drawn by
//! `renderer::modals::merge_entry` from QUEUE's own facts.
//!
//! Its links work inside the modal: the agent's code closes it and opens
//! the agent as a code does elsewhere, the arrow opens the entry's PR or
//! branch on GitHub, and a running entry's Live run closes it and opens
//! the entry panel over the chat on it (`open_merge_entry`, the live run
//! view: its LIVE section and its run's output, linked rather than drawn
//! twice). A drag over its text selects it and copies it, as
//! a drag over the chat does.
//!
//! The modal keeps the merge's id, so a new queue arriving keeps it on
//! the same merge; once the queue no longer has it, it says so.

use crate::app::modal::Dialog;
use crate::app::selection::Selection;
use crate::app::{contains, App};
use crate::events::MergeEntryView;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

/// Where a running entry's Live run button goes, then the entry's id: the
/// app opens the entry panel over the chat on it, no page.
pub(crate) const LIVE_RUN_SCHEME: &str = "aura-queue-live:";

/// The entry the modal shows, and what it drew last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::app) struct EntryModal {
    /// The channel whose queue holds it
    channel_id: String,
    /// Its entry's id
    entry_id: String,
    /// Each link drawn, by its place among them, where it is and what it
    /// opens
    links: Vec<(usize, Rect, String)>,
    /// The link under the pointer, by its place
    hovered: Option<usize>,
    /// Where the body's text was drawn, which a drag selects from
    body: Option<Rect>,
}

impl App {
    /// Open entry `entry_id` of the open channel's queue in the details
    /// modal.
    pub(crate) fn open_entry_modal(&mut self, entry_id: &str) {
        let Some(channel_id) = self.channels.open.clone() else {
            return;
        };
        self.open_dialog(Dialog::MergeEntry);
        self.channels.entry_modal = Some(EntryModal {
            channel_id,
            entry_id: entry_id.to_string(),
            ..EntryModal::default()
        });
    }

    /// Forget the modal's entry, as its dialog closes.
    pub(in crate::app) fn drop_entry_modal(&mut self) {
        self.channels.entry_modal = None;
    }

    /// The id of the entry the modal shows, while it is open.
    #[must_use]
    pub(crate) fn entry_modal_id(&self) -> Option<&str> {
        let modal = self.channels.entry_modal.as_ref()?;
        Some(modal.entry_id.as_str())
    }

    /// The entry the modal shows, while its queue holds it.
    #[must_use]
    pub(crate) fn entry_modal_entry(&self) -> Option<&MergeEntryView> {
        let modal = self.channels.entry_modal.as_ref()?;
        self.channel_queue(&modal.channel_id)?
            .entries
            .iter()
            .find(|entry| entry.id == modal.entry_id)
    }

    /// The modal's link under the pointer, by its place among them.
    #[must_use]
    pub(crate) fn entry_modal_hovered(&self) -> Option<usize> {
        self.channels.entry_modal.as_ref()?.hovered
    }

    /// Record what the modal drew this frame: its links and its body.
    pub(crate) fn set_entry_modal_marks(&mut self, links: Vec<(usize, Rect, String)>, body: Rect) {
        if let Some(modal) = self.channels.entry_modal.as_mut() {
            modal.links = links;
            modal.body = Some(body);
        }
    }

    /// The modal's link at a screen cell, by its place, and what it opens.
    fn entry_modal_link(&self, column: u16, row: u16) -> Option<(usize, String)> {
        let modal = self.channels.entry_modal.as_ref()?;
        modal
            .links
            .iter()
            .find(|(_, area, _)| contains(Some(*area), column, row))
            .map(|(at, _, url)| (*at, url.clone()))
    }

    /// A pointer event inside the modal: a link lights under the pointer
    /// and a press follows it; a drag elsewhere on its text selects it.
    /// Returns whether it took the event; the wheel it leaves.
    pub(in crate::app) fn entry_modal_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        let link = self.entry_modal_link(column, row);
        if let Some(modal) = self.channels.entry_modal.as_mut() {
            modal.hovered = link.as_ref().map(|(at, _)| *at);
        }
        let at = Position::new(column, row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => match link {
                Some((_, url)) => self.follow_entry_modal_link(&url),
                None => self.start_entry_modal_selection(at),
            },
            MouseEventKind::Drag(MouseButton::Left) => self.drag_entry_modal_selection(at),
            MouseEventKind::Up(MouseButton::Left) => self.end_entry_modal_selection(at),
            MouseEventKind::Moved => {}
            _ => return false,
        }
        true
    }

    /// Follow a link of the modal: Live run and the agent's code close it
    /// and open what they name; the arrow opens its page and leaves the
    /// modal open.
    fn follow_entry_modal_link(&mut self, url: &str) {
        if let Some(entry_id) = url.strip_prefix(LIVE_RUN_SCHEME) {
            let entry_id = entry_id.to_string();
            self.close_dialog();
            self.open_merge_entry(&entry_id);
            return;
        }
        if crate::app::agent_links::agent_link_id(url).is_some() {
            self.close_dialog();
        }
        self.follow_queue_link(url);
    }

    /// A press on the modal's text off its links: a selection starts
    /// there, inside the body.
    fn start_entry_modal_selection(&mut self, at: Position) {
        self.clear_selection();
        let body = self.channels.entry_modal.as_ref().and_then(|m| m.body);
        let Some(body) = body.filter(|body| body.contains(at)) else {
            return;
        };
        self.select.selection = Some(Selection::new(body, 0, at));
        self.select.selecting = Some(at);
    }

    fn drag_entry_modal_selection(&mut self, at: Position) {
        if self.select.selecting.is_none() {
            return;
        }
        if let Some(selection) = self.select.selection.as_mut() {
            selection.extend_to(at);
            self.select.selecting = Some(at);
        }
    }

    /// The button came up: copy what was selected, or drop an empty
    /// selection.
    fn end_entry_modal_selection(&mut self, at: Position) {
        if self.select.selecting.take().is_none() {
            return;
        }
        let selection = self.select.selection.as_mut();
        let picked = selection.is_some_and(|selection| {
            selection.extend_to(at);
            !selection.is_empty()
        });
        if picked {
            self.select.copy_requested = true;
        } else {
            self.select.selection = None;
        }
    }

    /// The selection over the modal, to light over it once it is drawn.
    #[must_use]
    pub(crate) fn entry_modal_selection(&self) -> Option<&Selection> {
        let body = self.channels.entry_modal.as_ref()?.body?;
        self.select
            .selection
            .as_ref()
            .filter(|selection| selection.bounds() == body)
    }
}
