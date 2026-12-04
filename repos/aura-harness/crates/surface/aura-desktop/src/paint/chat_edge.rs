//! The native chat riding on a drawer folding under it.
//!
//! The row under the chat's body is a drawer's top border. While a fold
//! moves that row, the chat is told how far ([`BodyEdge`]) and paints
//! its conversation into layers of its own, cut at the moved border.
//! Those are added once the fold has moved its rows, so the chat is not
//! moved twice and no row the fold keeps from before the click covers it
//! (`chat::paint::ride`).

use super::{fold, Painter, View};
use crate::chat::{BodyEdge, ChatCanvas};
use ratatui::layout::Position;

/// `chat`, riding on the fold `view` is painted with when it moves the
/// row under the chat's body.
pub(super) fn riding<'a>(view: &View<'_>, chat: &ChatCanvas<'a>) -> ChatCanvas<'a> {
    ChatCanvas {
        edge: body_edge(view, chat),
        ..*chat
    }
}

/// Where the fold of `view` draws the row under `chat`'s body, when it
/// moves it.
fn body_edge(view: &View<'_>, chat: &ChatCanvas<'_>) -> Option<BodyEdge> {
    let fold = view.fold.as_ref()?;
    let body = chat.view?.body;
    let by = fold::row_shift(view, fold, Position::new(body.x, body.bottom()))?;
    Some(BodyEdge {
        motion: fold.motion,
        by,
        ahead: 1.0 - fold.at.clamp(0.0, 1.0),
    })
}

impl Painter {
    /// Draw the chat riding on a fold over the rows the fold moved.
    pub(super) fn add_riding(&mut self) {
        let riding = self.chat.riding();
        self.scene.quads.extend_from_slice(&riding.under);
        self.scene.quads.extend_from_slice(&riding.over);
    }
}
