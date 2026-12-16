//! What of the screen the pointer decides, for [`App::handle_mouse`] to
//! tell whether a move or a drag changed how the screen looks.
//!
//! A front end that redraws only when it is told so (the desktop window)
//! asks for a frame from that answer alone. Every pointer state a
//! renderer reads to light or move something therefore belongs in
//! [`PointerLook`]: one left out lights late, when something unrelated
//! asks for a frame, and the hover seems to lag behind the pointer.

use super::project_drag::ProjectDragHit;
use super::queue_panel::{QueueDrag, QueueSpot};
use super::reorder::ReorderHit;
use super::selection::{Point, Selection};
use super::shell::ShellHover;
use super::{App, HoverTarget};

/// The pointer state the screen shows, compared before and after a
/// pointer event.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PointerLook {
    hover: Option<HoverTarget>,
    selection: Option<(Point, Point)>,
    /// The context menu's selected row and its submenu's, and the
    /// mention picker's
    menu: Option<(usize, Option<usize>)>,
    mention: usize,
    project_moves: usize,
    project_drag: Option<ProjectDragHit>,
    /// A channel or channel group dragged in CHANNELS
    channel_drag: Option<ReorderHit>,
    queue: (Option<QueueSpot>, Option<QueueDrag>),
    /// The to-do drawer's lit buttons and rows, and its lit item
    todo_drawer: ([bool; 5], Option<usize>),
    plan_bar: bool,
    /// The dock's icon or the shell page's area or row under the pointer
    shell: Option<ShellHover>,
    /// The merge entry modal's link under the pointer
    entry_link: Option<usize>,
    /// The scrollbar held, the chat's scroll and the detail view's
    scroll: (bool, usize, usize),
    /// How many times a drag moved a side panel's scrollbar
    scrollbar_moves: u64,
    /// A redraw asked for by what lights itself without a field here,
    /// as the image viewer's buttons and the text menu do
    redraw: bool,
}

impl App {
    /// The pointer state the screen shows right now.
    pub(super) fn pointer_look(&self) -> PointerLook {
        let menu = self.context_menu.as_ref().map(|menu| {
            let submenu = menu.submenu.as_ref().map(|submenu| submenu.selected);
            (menu.selected, submenu)
        });
        PointerLook {
            hover: self.hover,
            selection: self.select.selection.as_ref().map(Selection::ends),
            menu,
            mention: self.mention_cursor(),
            project_moves: self.project_list.project_moves,
            project_drag: self.project_drag_hit(),
            channel_drag: self.channel_drag_hit(),
            queue: self.queue_pointer_state(),
            todo_drawer: self.todo_drawer_pointer_state(),
            plan_bar: self.plan_bar_pointer_state(),
            shell: self.shell_hover(),
            entry_link: self.entry_modal_hovered(),
            scroll: (
                self.scrollbar_held(),
                self.scroll_offset,
                self.detail.scroll,
            ),
            scrollbar_moves: self.panel_scrollbar_moves(),
            redraw: self.ticks.redraw,
        }
    }
}
