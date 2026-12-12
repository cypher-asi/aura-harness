//! What is under the pointer in the native chat: a link, a code block's
//! copy button, a group of steps to open or close, an attachment, a plan
//! card or its chevron, or text, by the block and element it is in.
//!
//! Painting a block notes where each of these went, from the block's
//! top ([`Spot`]); the painter keeps where each block went on screen
//! last frame, so the pointer is matched against what it sees.

use super::select::Mark;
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
    /// Text `part` of element `element`, laid out as `layout` from the
    /// spot's top left. A line of a code block that scrolls sideways is
    /// `scroll: Some(px)`: the spot is the box's text window, its layout
    /// starts `px` left of the spot, and what lies outside the spot is
    /// hidden ([`Spot::text_left`]).
    Text {
        element: usize,
        part: usize,
        layout: Arc<RichLayout>,
        scroll: Option<f32>,
    },
    /// Row `part` of element `element`, laid out in cells `cell` pixels
    /// wide from the spot's left: its text, as copying takes it
    Cells {
        element: usize,
        part: usize,
        text: Arc<str>,
        cell: f32,
    },
    /// The copy button of the code block that is element `element`
    Copy { element: usize },
    /// The box of the code block that is element `element`, which the
    /// wheel scrolls sideways when its longest line is `overflow` pixels
    /// wider than its text window; its thumb travels `travel` pixels
    /// (`chat/code/scroll.rs`)
    CodeArea {
        element: usize,
        overflow: f32,
        travel: f32,
    },
    /// The scroll bar thumb of the code block that is element `element`
    CodeThumb { element: usize },
    /// Copy button `index` of the block's rows (`ChatBlock::copies`),
    /// such as a boot console's on its header
    RowCopy { index: usize },
    /// A row that opens or closes the whole block: an inbox message's
    /// headline
    Toggle,
    /// Row `row` of the block's rows that does something when clicked
    /// (`ChatBlock::toggles`): a group's header, one of its steps, a
    /// `records for this turn` fold or a record it lists
    RowToggle { row: usize },
    /// Attachment `index` of the block
    Attachment { index: usize },
    /// The plan card the block is, which opens its plan
    Plan,
    /// The chevron of the plan card the block is, which folds or opens it
    PlanFold,
    /// To-do `index` of the open plan card the block is: a click opens
    /// the plan, as the card does; a right click opens the to-do's menu
    PlanTodo { index: usize },
    /// The avatar beside a header whose sender's name is link `link` of
    /// the block, which opens what the name does
    Avatar { link: usize },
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
    /// The scroll bar thumb of the code block that is element `element`
    /// of block `block`, which a drag moves
    CodeThumb {
        block: u64,
        element: usize,
    },
    RowCopy {
        block: u64,
        index: usize,
    },
    Toggle {
        block: u64,
    },
    /// Row `row` of block `block`'s rows, which folds or opens what it
    /// heads, or shows a record
    RowToggle {
        block: u64,
        row: usize,
    },
    Attachment {
        block: u64,
        index: usize,
    },
    /// The plan card that is block `block`
    Plan {
        block: u64,
    },
    /// The chevron of the plan card that is block `block`
    PlanFold {
        block: u64,
    },
    /// To-do `index` of the plan card that is block `block`
    PlanTodo {
        block: u64,
        index: usize,
    },
    /// The tail's `show all thinking` / `hide thinking` row, for the
    /// running thought in block `block`
    Thought {
        block: u64,
    },
    /// The tail's working line while a tool call runs, for the call in
    /// block `block`
    RunningTool {
        block: u64,
    },
    /// Text that links nowhere: byte `byte` of text `part` of element
    /// `element`
    Text {
        block: u64,
        element: usize,
        part: usize,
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
            Self::RowCopy { block, index } => Some(ChatAction::CopyRow { block, index }),
            Self::Toggle { block } => Some(ChatAction::ToggleGroup { block }),
            Self::RowToggle { block, row } => Some(ChatAction::ToggleRow { block, row }),
            Self::Attachment { block, index } => Some(ChatAction::OpenAttachment { block, index }),
            Self::Plan { block } | Self::PlanTodo { block, .. } => {
                Some(ChatAction::OpenPlan { block })
            }
            Self::PlanFold { block } => Some(ChatAction::TogglePlan { block }),
            Self::Thought { block } => Some(ChatAction::ToggleThought { block }),
            Self::RunningTool { block } => Some(ChatAction::ToggleRunningTool { block }),
            Self::Text { .. } | Self::CodeThumb { .. } => None,
        }
    }

    /// Whether it may be drawn differently while the pointer is on it:
    /// a link or a button can light up. Text looks the same wherever the
    /// pointer is on it; only the cursor changes, which the window sets
    /// without a frame.
    #[must_use]
    pub const fn lights(self) -> bool {
        !matches!(self, Self::Text { .. })
    }
}

/// What of `spots`, painted in block `block` with its top at `top`, is
/// at `at`. Buttons are matched before the text under them, and a
/// button drawn on a row that folds (a copy button on a boot console's
/// header) before the row, so its click never folds it.
pub fn hit_in(block: u64, spots: &[Spot], top: f32, at: Point) -> Option<ChatHit> {
    let inside = |spot: &&Spot| {
        let [x0, y0, x1, y1] = spot.rect;
        (x0..x1).contains(&at.x) && (top + y0..top + y1).contains(&at.y)
    };
    // A code block's box only takes the wheel: the text in it is hit.
    let buttons = (spots.iter())
        .filter(|spot| !spot.kind.is_text() && !matches!(spot.kind, SpotKind::CodeArea { .. }));
    let toggles = buttons.clone().filter(|spot| spot.kind.is_toggle());
    let others = buttons.filter(|spot| !spot.kind.is_toggle());
    if let Some(spot) = others.chain(toggles).find(inside) {
        return match spot.kind {
            SpotKind::Copy { element } => Some(ChatHit::Copy { block, element }),
            SpotKind::CodeThumb { element } => Some(ChatHit::CodeThumb { block, element }),
            SpotKind::RowCopy { index } => Some(ChatHit::RowCopy { block, index }),
            SpotKind::Toggle => Some(ChatHit::Toggle { block }),
            SpotKind::RowToggle { row } => Some(ChatHit::RowToggle { block, row }),
            SpotKind::Attachment { index } => Some(ChatHit::Attachment { block, index }),
            SpotKind::Plan => Some(ChatHit::Plan { block }),
            SpotKind::PlanFold => Some(ChatHit::PlanFold { block }),
            SpotKind::PlanTodo { index } => Some(ChatHit::PlanTodo { block, index }),
            SpotKind::Avatar { link } => Some(ChatHit::Link { block, link }),
            SpotKind::Text { .. } | SpotKind::Cells { .. } | SpotKind::CodeArea { .. } => None,
        };
    }
    let spot = spots.iter().find(inside)?;
    let (x, y) = (at.x - spot.text_left(), at.y - top - spot.rect[1]);
    if let SpotKind::Text { layout, .. } = &spot.kind {
        if let Some(link) = layout.link_at(x, y) {
            return Some(ChatHit::Link { block, link });
        }
    }
    let (element, part) = spot.kind.text_part()?;
    Some(ChatHit::Text {
        block,
        element,
        part,
        byte: spot.kind.byte_at(x, y)?,
    })
}

/// The place in the text of `spots`, painted in block `block` with its
/// top at `top`, nearest `at`: in the text under it, else the start of
/// the nearest text below or the end of the nearest above, or the edge
/// of the one beside it on its line.
pub fn mark_in(block: u64, spots: &[Spot], top: f32, at: Point) -> Option<Mark> {
    let away = |spot: &Spot| {
        let [x0, y0, x1, y1] = spot.rect;
        let dy = (top + y0 - at.y).max(at.y - top - y1).max(0.0);
        let dx = (x0 - at.x).max(at.x - x1).max(0.0);
        (dy, dx)
    };
    let spot = (spots.iter().filter(|spot| spot.kind.is_text())).min_by(|a, b| {
        away(a)
            .partial_cmp(&away(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let (element, part) = spot.kind.text_part()?;
    let [_, y0, _, y1] = spot.rect;
    let byte = if at.y < top + y0 {
        0
    } else if at.y >= top + y1 {
        spot.kind.text_len()
    } else {
        spot.kind
            .byte_at(at.x - spot.text_left(), at.y - top - y0)?
    };
    Some(Mark {
        block,
        element,
        part,
        byte,
    })
}

impl Spot {
    /// Where its text's layout starts across the window: its left edge,
    /// or left of it by as far as its code block is scrolled.
    pub fn text_left(&self) -> f32 {
        match self.kind {
            SpotKind::Text {
                scroll: Some(px), ..
            } => self.rect[0] - px,
            _ => self.rect[0],
        }
    }

    /// The left and right edges its text is cut to, when it is a line of
    /// a code block that scrolls sideways.
    pub const fn text_window(&self) -> Option<(f32, f32)> {
        match self.kind {
            SpotKind::Text {
                scroll: Some(_), ..
            } => Some((self.rect[0], self.rect[2])),
            _ => None,
        }
    }
}

impl SpotKind {
    /// Whether it is a row that folds or acts on a click, which the
    /// buttons drawn on it take the click before.
    pub const fn is_toggle(&self) -> bool {
        matches!(self, Self::Toggle | Self::RowToggle { .. })
    }

    /// Whether a selection can reach it.
    pub const fn is_text(&self) -> bool {
        matches!(self, Self::Text { .. } | Self::Cells { .. })
    }

    /// The element and part of text a selection reaches in it.
    pub const fn text_part(&self) -> Option<(usize, usize)> {
        match self {
            Self::Text { element, part, .. } | Self::Cells { element, part, .. } => {
                Some((*element, *part))
            }
            _ => None,
        }
    }

    /// The byte a caret at `(x, y)` from the spot's top left goes
    /// before, in text.
    pub fn byte_at(&self, x: f32, y: f32) -> Option<usize> {
        match self {
            Self::Text { layout, .. } => Some(layout.byte_at(x, y)),
            Self::Cells { text, cell, .. } => Some(column_byte(text, x / cell)),
            _ => None,
        }
    }

    /// The length of its text in bytes.
    pub fn text_len(&self) -> usize {
        match self {
            Self::Text { layout, .. } => layout.text.len(),
            Self::Cells { text, .. } => text.len(),
            _ => 0,
        }
    }
}

/// The byte of `text`, set in cells, a caret `columns` from its left
/// goes before: the nearer edge of the character there.
pub fn column_byte(text: &str, columns: f32) -> usize {
    let mut at = 0.0;
    for (byte, c) in text.char_indices() {
        let wide = width_of(c);
        if columns < at + wide / 2.0 {
            return byte;
        }
        at += wide;
    }
    text.len()
}

/// The columns `text` takes, set in cells.
pub fn columns_of(text: &str) -> f32 {
    text.chars().map(width_of).sum()
}

fn width_of(c: char) -> f32 {
    let wide = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
    f32::from(u8::try_from(wide).unwrap_or(2))
}
