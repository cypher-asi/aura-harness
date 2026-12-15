//! The hover card of a merge (`renderer::merge_card`), open while the
//! pointer is on an entry's title in QUEUE
//! ([`QueueLink::Entry`] with [`ENTRY_TITLE`]) or on a landed merge's
//! name in HISTORY ([`HoverTarget::ChannelHistoryMerge`]). Both underline
//! as links and light their row; a click does what the row's does. The
//! card closes when the pointer leaves the title, when the entry leaves
//! the queue the session sent or scrolls off, and while a modal is open.
//!
//! What the card shows is the entry as the queue's view has it, the
//! commits and linked todos its push recorded included, and the todos
//! of the lists the UI holds that its branch delivers
//! ([`App::merge_card_todos`]): nothing is asked for on hover.

use crate::app::{App, HoverTarget, QueueLink, SidePanelTab};
use crate::events::{EntryTodoView, MergeEntryView, TodoView};
use ratatui::layout::Rect;

use super::queue::ENTRY_TITLE;

/// Where the card of a merge goes: the entry, the screen row its title is
/// on, and where the list's rows were drawn.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MergeCardSpot<'a> {
    pub entry: &'a MergeEntryView,
    pub row: u16,
    pub rows: Rect,
}

/// A todo a merge delivers, as its card lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeliveredTodo {
    /// What it asked
    pub text: String,
    /// The code of the member that did it, when known
    pub by: Option<String>,
    /// Whether it is done, proved
    pub done: bool,
}

impl App {
    /// The merge whose card is open: the pointer is on its title in QUEUE
    /// or its name in HISTORY, and it is on screen.
    #[must_use]
    pub(crate) fn hovered_merge_card(&self) -> Option<MergeCardSpot<'_>> {
        match (self.hover()?, self.side.tab) {
            (
                HoverTarget::ChannelQueueLink(QueueLink::Entry(index, ENTRY_TITLE)),
                SidePanelTab::ChannelQueue,
            ) => {
                let key = QueueLink::Entry(index, ENTRY_TITLE);
                let row = self.channel_queue_link_area(key)?.y;
                let rows = self.channels.queue.rows_area?;
                let entry = self.open_channel_queue()?.entries.get(index)?;
                Some(MergeCardSpot { entry, row, rows })
            }
            (HoverTarget::ChannelHistoryMerge(_), SidePanelTab::ChannelHistory) => {
                self.hovered_history_merge()
            }
            _ => None,
        }
    }

    /// The todos `entry` delivers: those its push linked, as the list
    /// they are on says now when the UI holds it, then each todo of the
    /// lists the UI holds that is proved by its branch or merge commit
    /// ([`MergeEntryView::delivers`]). Each is done by the member it was
    /// given to, else the one that pushed the entry; listed once.
    #[must_use]
    pub(crate) fn merge_card_todos(&self, entry: &MergeEntryView) -> Vec<DeliveredTodo> {
        let owner = self.queue_owner(entry).map(|owner| owner.code);
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut todos = Vec::new();
        for linked in &entry.todos {
            let held = self.held_todo(linked);
            seen.push((linked.list.clone(), linked.id.clone()));
            todos.push(DeliveredTodo {
                text: held.map_or_else(|| linked.text.clone(), |todo| todo.content.clone()),
                by: held
                    .and_then(|todo| todo.assignee.clone())
                    .or_else(|| owner.clone()),
                done: held.is_some_and(TodoView::is_done) || entry_landed(entry),
            });
        }
        for (list, todo) in self.held_todos() {
            let proved = todo
                .proof
                .as_ref()
                .is_some_and(|proof| entry.delivers(proof));
            let id = todo.id.clone().unwrap_or_default();
            if !proved || seen.iter().any(|(l, i)| l == list && *i == id) {
                continue;
            }
            seen.push((list.to_string(), id));
            todos.push(DeliveredTodo {
                text: todo.content.clone(),
                by: todo.assignee.clone().or_else(|| owner.clone()),
                done: todo.is_done(),
            });
        }
        todos
    }

    /// The todo `linked` names, on the list the UI holds for its agent.
    fn held_todo(&self, linked: &EntryTodoView) -> Option<&TodoView> {
        let hud = self.hud_of(&linked.list)?;
        (hud.todos.iter()).find(|todo| todo.id.as_deref() == Some(linked.id.as_str()))
    }

    /// Every todo of the lists the UI holds, with the agent whose it is
    /// ([`App::held_huds`]).
    fn held_todos(&self) -> Vec<(&str, &TodoView)> {
        (self.held_huds().into_iter())
            .flat_map(|(agent, hud)| hud.todos.iter().map(move |todo| (agent, todo)))
            .collect()
    }
}

/// Whether `entry` landed: what it delivers is done.
fn entry_landed(entry: &MergeEntryView) -> bool {
    entry.state == crate::events::MergeStateView::Merged
}
