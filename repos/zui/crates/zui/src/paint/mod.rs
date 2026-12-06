//! The display list: what a laid-out tree paints, for any backend to
//! draw. A GPU backend turns it into quads, a terminal one into cells.

mod painter;

pub use painter::paint;

use crate::component::{Cursor, Key, Run};
use crate::geom::{Color, Point, Rect};
use crate::style::{Border, Shadow, TextAlign, TextStyle};

/// A layer's effect on everything painted until it is popped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// 0 to 1
    pub opacity: f32,
    pub offset: Point,
    pub scale: f32,
    /// The point the scale is about
    pub origin: Point,
}

/// One thing to paint, back to front.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A box: its fill, border, corners and shadow
    Rect {
        rect: Rect,
        fill: Option<Color>,
        border: Option<Border>,
        radius: f32,
        shadow: Option<Shadow>,
    },
    /// A line of text, centred down the rectangle, placed across it by
    /// `align`
    Text {
        rect: Rect,
        text: String,
        style: TextStyle,
        align: TextAlign,
        color: Color,
    },
    /// A line of runs one after another, centred down the rectangle,
    /// placed across it by `align`; a run without a colour of its own is
    /// in `color`, the node's (see [`Run`])
    Runs {
        rect: Rect,
        runs: Vec<Run>,
        style: TextStyle,
        align: TextAlign,
        color: Color,
    },
    /// An icon by name, centred in the rectangle
    Icon {
        rect: Rect,
        name: &'static str,
        color: Color,
    },
    /// An image by id, filling the rectangle
    Image {
        rect: Rect,
        id: u64,
    },
    /// Cut what follows to the rectangle, within any cut already on
    PushClip(Rect),
    PopClip,
    PushLayer(Layer),
    PopLayer,
    /// A region the pointer can hit: where it is on screen (moved by its
    /// layers and cut by its clips), its key and the pointer's look
    Hit {
        rect: Rect,
        key: Key,
        cursor: Cursor,
    },
}

/// The items of a frame, back to front.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayList {
    pub items: Vec<Item>,
}

impl DisplayList {
    /// The topmost hit region under `at`, with the pointer's look there.
    #[must_use]
    pub fn hit(&self, at: Point) -> Option<(&Key, Cursor)> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Hit { rect, key, cursor } if rect.contains(at) => Some((key, *cursor)),
            _ => None,
        })
    }

    /// Every hit region, back to front.
    pub fn hits(&self) -> impl Iterator<Item = (&Key, Rect)> {
        self.items.iter().filter_map(|item| match item {
            Item::Hit { rect, key, .. } => Some((key, *rect)),
            _ => None,
        })
    }

    /// Every text run's text, in paint order: what a test reads.
    #[must_use]
    pub fn texts(&self) -> Vec<&str> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Text { text, .. } => Some(vec![text.as_str()]),
                Item::Runs { runs, .. } => Some(runs.iter().map(|run| run.text.as_str()).collect()),
                _ => None,
            })
            .flatten()
            .collect()
    }
}
