//! The avatar box beside each group's header as a link to the sender's
//! chat: a click on either of its rows opens what a click on the name
//! beside it does, and the pointer over it underlines that name. Only the
//! avatars of a header whose name is a link are, so the user's and a
//! label no one agent has stay plain.
//!
//! The box sits in the gutter left of the chat's text column, outside the
//! cells [`App::link_at`] looks in for the text's links, so its rows are
//! kept apart, each with the cells it covered, and forgotten when a menu
//! or another view is drawn over them.

use super::{App, LinkHit};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;

/// A row of an avatar box as drawn in the last frame, the link of its
/// header's name, and what its cells held then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownAvatar {
    /// The row's screen cells
    cells: Rect,
    /// The link of the sender's name on the header beside it
    hit: LinkHit,
    /// What `cells` held when drawn
    symbols: String,
}

impl App {
    /// Record the rows of the avatar boxes drawn into `buffer` this frame
    /// that link to their sender's chat: each row's screen cells and the
    /// link of the name beside it.
    pub(crate) fn set_avatar_links(&mut self, rows: Vec<(Rect, LinkHit)>, buffer: &Buffer) {
        self.chat.avatar_links = rows
            .into_iter()
            .map(|(cells, hit)| ShownAvatar {
                cells,
                hit,
                symbols: symbols(buffer, cells),
            })
            .collect();
    }

    /// Forget the avatar links a menu or overlay was drawn over.
    pub(super) fn drop_covered_avatars(&mut self, buffer: &Buffer) {
        (self.chat.avatar_links).retain(|shown| symbols(buffer, shown.cells) == shown.symbols);
    }

    /// The link of the avatar at a screen cell, from the last frame.
    pub(in crate::app) fn avatar_link_at(&self, column: u16, row: u16) -> Option<&LinkHit> {
        let at = ratatui::layout::Position::new(column, row);
        (self.chat.avatar_links.iter())
            .find(|shown| shown.cells.contains(at))
            .map(|shown| &shown.hit)
    }
}

/// What `cells` of `buffer` hold.
fn symbols(buffer: &Buffer, cells: Rect) -> String {
    let cells = cells.intersection(buffer.area);
    (cells.top()..cells.bottom())
        .flat_map(|y| (cells.left()..cells.right()).map(move |x| (x, y)))
        .filter_map(|at| buffer.cell(at).map(Cell::symbol))
        .collect()
}
