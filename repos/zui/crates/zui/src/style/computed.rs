//! [`ComputedStyle`]: a node's look with every token resolved, what
//! layout and painting read.

use super::decl::Declarations;
use super::token::{Shadow, TextStyle, Tokens};
use super::value::{FromToken, Value};
use crate::geom::{Color, Edges};
use crate::motion::MotionSpec;

/// Where a line of text sits across its box, as CSS's `text-align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// From the box's left edge
    #[default]
    Start,
    /// On the box's middle
    Center,
    /// Up to the box's right edge
    End,
}

/// A resolved border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Color,
}

/// A node's look, resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedStyle {
    pub fill: Option<Color>,
    /// Inherited from the parent unless a rule sets it
    pub text: Color,
    pub border: Option<Border>,
    pub radius: f32,
    pub padding: Edges,
    pub gap: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Inherited from the parent unless a rule sets it
    pub type_style: TextStyle,
    /// Inherited from the parent unless a rule sets it
    pub text_align: TextAlign,
    pub opacity: f32,
    pub shadow: Option<Shadow>,
    pub transition: Option<MotionSpec>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            fill: None,
            text: Color::rgb(0, 0, 0),
            border: None,
            radius: 0.0,
            padding: Edges::default(),
            gap: 0.0,
            width: None,
            height: None,
            type_style: TextStyle::default(),
            text_align: TextAlign::Start,
            opacity: 1.0,
            shadow: None,
            transition: None,
        }
    }
}

impl ComputedStyle {
    /// What a child starts from: the inherited properties (text colour,
    /// style and alignment) of `self`, the rest at their defaults.
    #[must_use]
    pub fn inherited(&self) -> Self {
        Self {
            text: self.text,
            type_style: self.type_style,
            text_align: self.text_align,
            ..Self::default()
        }
    }

    /// `declarations` resolved against `tokens` over `parent`'s inherited
    /// properties. A token that is missing, or of the wrong kind, leaves
    /// the property at what it would be without the declaration.
    #[must_use]
    pub fn compute(declarations: &Declarations, tokens: &Tokens, parent: &Self) -> Self {
        let mut out = parent.inherited();
        let r = |value: Option<Value<f32>>| value.and_then(|v| v.resolve(tokens));
        out.fill = resolve(declarations.fill, tokens);
        out.text = resolve(declarations.text, tokens).unwrap_or(out.text);
        out.border = declarations.border.and_then(|b| {
            Some(Border {
                width: b.width.resolve(tokens)?,
                color: b.color.resolve(tokens)?,
            })
        });
        out.radius = r(declarations.radius).unwrap_or(0.0);
        let [top, right, bottom, left] = declarations.padding.map(|p| r(p).unwrap_or(0.0));
        out.padding = Edges {
            top,
            right,
            bottom,
            left,
        };
        out.gap = r(declarations.gap).unwrap_or(0.0);
        out.width = r(declarations.width);
        out.height = r(declarations.height);
        out.type_style = resolve(declarations.type_style, tokens).unwrap_or(out.type_style);
        out.text_align = declarations.text_align.unwrap_or(out.text_align);
        out.opacity = declarations.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
        out.shadow = resolve(declarations.shadow, tokens);
        out.transition = declarations.transition.map(|t| MotionSpec {
            duration: t
                .duration
                .resolve(tokens)
                .unwrap_or(MotionSpec::STANDARD.duration),
            easing: t
                .easing
                .resolve(tokens)
                .unwrap_or(MotionSpec::STANDARD.easing),
        });
        out
    }
}

fn resolve<T: FromToken>(value: Option<Value<T>>, tokens: &Tokens) -> Option<T> {
    value.and_then(|v| v.resolve(tokens))
}
