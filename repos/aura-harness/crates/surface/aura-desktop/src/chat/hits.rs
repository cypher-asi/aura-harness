//! What is under the pointer in the native chat: a link, a code block's
//! copy button, a group of steps to open or close, an attachment, or
//! text, by the block and element it is in.
//!
//! Painting a block notes where each of these went, from the block's
//! top ([`Spot`]); the painter keeps where each block went on screen
//! last frame, so the pointer is matched against what it sees.

use crate::geom::Point;
use crate::text::RichLayout;
use aura_ui_terminal::view::chat::ChatAction;
use std::sync::Arc;

/// Something painted that the pointer can reach, from its block's top.
#[derive(Debug, Clone)]
pub struct Spot {
    /// Left, top, right and bottom, x across the window and y from the
    /// block's top
    pub rect: [f32; 4],
    pub kind: SpotKind,
}

/// What a [`Spot`] is.
#[derive(Debug, Clone)]
pub enum SpotKind {
    /// Text of element `element`, laid out as `layout` from the spot's
    /// top left
    Text {
        element: usize,
        layout: Arc<RichLayout>,
    },
    /// The copy button of the code block that is element `element`
    Copy { element: usize },
    /// A row that opens or closes the block's steps
    Toggle,
    /// Attachment `index` of the block
    Attachment { index: usize },
}

/// What the pointer is over in the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatHit {
    Link {
        block: u64,
        link: usize,
    },
    Copy {
        block: u64,
        element: usize,
    },
    Toggle {
        block: u64,
    },
    Attachment {
        block: u64,
        index: usize,
    },
    /// Text that links nowhere: byte `byte` of element `element`
    Text {
        block: u64,
        element: usize,
        byte: usize,
    },
}

impl ChatHit {
    /// What a click on it asks of the chat; text asks nothing.
    #[must_use]
    pub const fn action(self) -> Option<ChatAction> {
        match self {
            Self::Link { block, link } => Some(ChatAction::OpenLink { block, link }),
            Self::Copy { block, element } => Some(ChatAction::CopyCode { block, element }),
            Self::Toggle { block } => Some(ChatAction::ToggleGroup { block }),
            Self::Attachment { block, index } => Some(ChatAction::OpenAttachment { block, index }),
            Self::Text { .. } => None,
        }
    }
}

/// What of `spots`, painted in block `block` with its top at `top`, is
/// at `at`. Buttons are matched before the text under them.
pub fn hit_in(block: u64, spots: &[Spot], top: f32, at: Point) -> Option<ChatHit> {
    let inside = |spot: &&Spot| {
        let [x0, y0, x1, y1] = spot.rect;
        (x0..x1).contains(&at.x) && (top + y0..top + y1).contains(&at.y)
    };
    let buttons = spots
        .iter()
        .filter(|spot| !matches!(spot.kind, SpotKind::Text { .. }));
    if let Some(spot) = buttons.clone().find(inside) {
        return match spot.kind {
            SpotKind::Copy { element } => Some(ChatHit::Copy { block, element }),
            SpotKind::Toggle => Some(ChatHit::Toggle { block }),
            SpotKind::Attachment { index } => Some(ChatHit::Attachment { block, index }),
            SpotKind::Text { .. } => None,
        };
    }
    let spot = spots.iter().find(inside)?;
    let SpotKind::Text { element, layout } = &spot.kind else {
        return None;
    };
    let (x, y) = (at.x - spot.rect[0], at.y - top - spot.rect[1]);
    if let Some(link) = layout.link_at(x, y) {
        return Some(ChatHit::Link { block, link });
    }
    Some(ChatHit::Text {
        block,
        element: *element,
        byte: layout.byte_at(x, y),
    })
}
