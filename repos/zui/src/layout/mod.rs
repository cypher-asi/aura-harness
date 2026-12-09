//! Layout: a small flex model in abstract units, so one engine serves
//! pixels and terminal cells.
//!
//! A tree is styled first ([`style_tree`]): each node's look resolved
//! against the theme, under its parent's. Then each node's hug size is
//! measured bottom up, and the tree is arranged top down into
//! rectangles ([`layout`]): rows and columns give children their hug
//! size along the axis, share what is left among `Fill` children by
//! weight, and place them by `Justify` and `CrossAlign`; stacks lay each
//! child over the whole box. Padding, gap and fixed sizes come from
//! style. A node's `reveal` scales its height and cuts its children.
//! Text, plain or rich, is a single line, measured by the backend's
//! [`TextMeasure`].

mod arrange;
mod measure;

use crate::component::{Content, Node, Run};
use crate::geom::{Rect, Size};
use crate::style::{ComputedStyle, TextStyle, Theme};
use std::borrow::Cow;

/// How big text and icons are: the backend's fonts, or a grid.
pub trait TextMeasure {
    /// How big `text` is in `style`.
    fn text(&self, text: &str, style: &TextStyle) -> Size;

    /// How big an icon is beside text of `style`: two of the font's
    /// advances, as a terminal draws an icon across two cells.
    fn icon(&self, style: &TextStyle) -> Size {
        let one = self.text("M", style);
        Size::new(one.w * 2.0, one.h)
    }

    /// How big a line of `runs` is in `style`: each run's text, one after
    /// another.
    fn runs(&self, runs: &[Run], style: &TextStyle) -> Size {
        runs.iter()
            .map(|run| self.text(&run.text, style))
            .fold(self.text("", style), |line, run| {
                Size::new(line.w + run.w, line.h.max(run.h))
            })
    }
}

/// A monospace grid: every character `advance` ems wide, every line
/// `line` ems tall, times the style's line height. With both 1 and a
/// type size of 1 it measures terminal cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonoMeasure {
    pub advance: f32,
    pub line: f32,
}

impl MonoMeasure {
    /// Terminal cells: a character a cell, a line a row.
    pub const CELLS: Self = Self {
        advance: 1.0,
        line: 1.0,
    };
}

impl TextMeasure for MonoMeasure {
    fn text(&self, text: &str, style: &TextStyle) -> Size {
        let chars = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
        Size::new(
            f32::from(chars) * self.advance * style.size,
            self.line * style.size * style.line,
        )
    }
}

/// A node with its look resolved, and its hug size once measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Styled<'a> {
    pub node: &'a Node,
    pub style: ComputedStyle,
    pub children: Vec<Styled<'a>>,
    /// Its size from its content, before `reveal`
    pub(crate) hug: Size,
    /// Its width from its content alone, before its `min_width`
    pub(crate) natural_w: f32,
}

/// `node`'s tree styled by `theme`, under a parent of look `parent`.
#[must_use]
pub fn style_tree<'a>(node: &'a Node, theme: &Theme, parent: &ComputedStyle) -> Styled<'a> {
    let mut style = theme.resolve(&node.classes, &node.variants, node.states, parent);
    if let Some(tint) = node.tint {
        style.text = tint;
    }
    let children = node
        .children
        .iter()
        .map(|child| style_tree(child, theme, &style))
        .collect();
    Styled {
        node,
        style,
        children,
        hug: Size::default(),
        natural_w: 0.0,
    }
}

/// A node laid out: where it is, how it looks, and its children.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOut<'a> {
    pub node: &'a Node,
    pub style: ComputedStyle,
    pub rect: Rect,
    pub children: Vec<LaidOut<'a>>,
}

/// `styled` laid out in `area` (the root takes it whole), text measured
/// by `measure`.
#[must_use]
pub fn layout<'a>(mut styled: Styled<'a>, area: Rect, measure: &dyn TextMeasure) -> LaidOut<'a> {
    measure::hug(&mut styled, measure);
    arrange::arrange(styled, area)
}

/// The text a text node shows: in capitals when its style says so,
/// borrowed as it is otherwise.
#[must_use]
pub fn shown_text<'a>(text: &'a str, style: &TextStyle) -> Cow<'a, str> {
    if style.caps {
        Cow::Owned(text.to_uppercase())
    } else {
        Cow::Borrowed(text)
    }
}

/// What `node` shows of its own measures, before padding.
fn content_size(node: &Node, style: &ComputedStyle, measure: &dyn TextMeasure) -> Size {
    match &node.content {
        Content::Box | Content::Image(_) => Size::default(),
        Content::Text(text) => {
            measure.text(&shown_text(text, &style.type_style), &style.type_style)
        }
        Content::Icon(_) => measure.icon(&style.type_style),
        Content::Rich(runs) => measure.runs(runs, &style.type_style),
    }
}
