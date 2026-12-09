//! [`Node`]: what a component's view returns. A tree of boxes, text,
//! icons and images, each with a key, style classes, variants, its
//! interaction states and layout intent. A node has no field for a
//! colour, a size or a duration: its look comes from the theme.

use super::run::Run;
use crate::geom::{Color, Point, Rect};
use crate::style::{State, StateSet};
use std::fmt;

/// A node's name among its siblings and in the frame, to find its bounds
/// and hits by.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Key(String);

impl Key {
    /// The key `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The key of `part` inside the node of this key: `row/3/copy`.
    #[must_use]
    pub fn child(&self, part: impl fmt::Display) -> Self {
        Self(format!("{}/{part}", self.0))
    }

    /// Its text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Key {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for Key {
    fn from(name: String) -> Self {
        Self(name)
    }
}

/// How a box lays its children out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Left to right
    Row,
    /// Top to bottom
    #[default]
    Column,
    /// On top of each other, each in the whole box
    Stack,
}

/// How big a node is along an axis, unless its style sets a size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Sizing {
    /// As big as its content
    #[default]
    Hug,
    /// A share of the room left, by weight
    Fill(u16),
    /// This fraction of the parent's inside, 0 to 1: a dynamic value,
    /// such as a progress bar's
    Share(f32),
}

/// Where children go along the main axis when there is room to spare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    /// The first at the start, the last at the end, the rest spread
    SpaceBetween,
}

/// Where children go across the main axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrossAlign {
    Start,
    Center,
    End,
    /// As long as the box is across, as CSS's default
    #[default]
    Stretch,
}

/// The pointer's look over a hit region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cursor {
    #[default]
    Default,
    Pointer,
    Text,
    ResizeColumn,
    ResizeRow,
    Grab,
}

/// What a node shows of its own, besides its children.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Content {
    /// Nothing: a box
    #[default]
    Box,
    /// A run of text in the node's text style and colour
    Text(String),
    /// An icon by name, in the node's text colour
    Icon(&'static str),
    /// An image the backend knows by id
    Image(u64),
    /// A line of runs, each with the look its data gives it
    Rich(Vec<Run>),
}

/// Values behaviors animate, which the painter applies: the only numbers
/// a node holds besides dynamic sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animated {
    /// 0 to 1, times the style's
    pub opacity: f32,
    /// Moved by this much, without moving anything around it
    pub offset: Point,
    /// Scaled about its middle
    pub scale: f32,
    /// How much of its height shows, 0 to 1, the rest cut off: a fold's
    /// fraction. `None` shows all of it.
    pub reveal: Option<f32>,
}

impl Default for Animated {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            offset: Point::default(),
            scale: 1.0,
            reveal: None,
        }
    }
}

/// A node of a view.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub key: Option<Key>,
    pub content: Content,
    pub classes: Vec<&'static str>,
    pub variants: Vec<&'static str>,
    pub states: StateSet,
    pub direction: Direction,
    pub width: Sizing,
    pub height: Sizing,
    pub justify: Justify,
    pub align: CrossAlign,
    /// Whether children are cut to the box
    pub clip: bool,
    /// Where it goes, from its parent's top left corner, when its logic
    /// worked that out: out of its parent's flow, taking no room there,
    /// as CSS's absolute position. A dynamic value, as `offset` is.
    pub placed: Option<Rect>,
    /// A colour the data gives its text and icons, not the design: a
    /// status's colour as the app reports it. Inherited by its children
    /// as the text colour is; `None` takes the theme's.
    pub tint: Option<Color>,
    pub animated: Animated,
    /// The pointer's look when the node is a hit region; `None` is no
    /// region. A region needs a key.
    pub hit: Option<Cursor>,
    pub children: Vec<Node>,
}

impl Node {
    /// A box laying its children out top to bottom.
    #[must_use]
    pub fn column() -> Self {
        Self::default()
    }

    /// A box laying its children out left to right.
    #[must_use]
    pub fn row() -> Self {
        Self {
            direction: Direction::Row,
            ..Self::default()
        }
    }

    /// A box laying its children on top of each other.
    #[must_use]
    pub fn stack() -> Self {
        Self {
            direction: Direction::Stack,
            ..Self::default()
        }
    }

    /// A run of text.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: Content::Text(text.into()),
            ..Self::default()
        }
    }

    /// A line of rich text: `runs` one after another.
    #[must_use]
    pub fn rich(runs: Vec<Run>) -> Self {
        Self {
            content: Content::Rich(runs),
            ..Self::default()
        }
    }

    /// An icon by name.
    #[must_use]
    pub fn icon(name: &'static str) -> Self {
        Self {
            content: Content::Icon(name),
            ..Self::default()
        }
    }

    /// An image by id.
    #[must_use]
    pub fn image(id: u64) -> Self {
        Self {
            content: Content::Image(id),
            ..Self::default()
        }
    }

    /// An empty box taking the room left along its parent's axis.
    #[must_use]
    pub fn spacer() -> Self {
        Self {
            width: Sizing::Fill(1),
            height: Sizing::Fill(1),
            ..Self::default()
        }
    }
}

mod build;

impl Node {
    /// Every node of the tree, depth first, this one first.
    pub fn walk(&self) -> Box<dyn Iterator<Item = &Self> + '_> {
        Box::new(std::iter::once(self).chain(self.children.iter().flat_map(Self::walk)))
    }

    /// The node keyed `key` in the tree.
    #[must_use]
    pub fn find(&self, key: &Key) -> Option<&Self> {
        self.walk().find(|node| node.key.as_ref() == Some(key))
    }

    /// Whether it has class `class`.
    #[must_use]
    pub fn has_class(&self, class: &str) -> bool {
        self.classes.contains(&class)
    }

    /// Whether it is in `state`.
    #[must_use]
    pub const fn is(&self, state: State) -> bool {
        self.states.contains(state)
    }
}
