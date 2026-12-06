//! [`Declarations`]: the properties a style rule sets, each to a
//! [`Value`]. A rule sets any subset; the cascade lays them over each
//! other ([`Declarations::merge`]).

use super::computed::{Sides, TextAlign};
use super::token::{Shadow, TextStyle, Token, TokenKind};
use super::value::Value;
use crate::geom::Color;
use crate::motion::Easing;
use std::time::Duration;

/// A border: its width and colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderValue {
    pub width: Value<f32>,
    pub color: Value<Color>,
}

/// A transition: how long a change of look takes, and on which curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionValue {
    pub duration: Value<Duration>,
    pub easing: Value<Easing>,
}

/// The properties a rule sets; `None` leaves one to rules under it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Declarations {
    pub fill: Option<Value<Color>>,
    pub text: Option<Value<Color>>,
    pub border: Option<BorderValue>,
    /// The sides the border runs along; all four when no rule says
    pub border_sides: Option<Sides>,
    pub radius: Option<Value<f32>>,
    /// Top, right, bottom, left
    pub padding: [Option<Value<f32>>; 4],
    pub gap: Option<Value<f32>>,
    pub width: Option<Value<f32>>,
    /// The least a hugging box is wide, while its parent has the room
    pub min_width: Option<Value<f32>>,
    pub height: Option<Value<f32>>,
    pub type_style: Option<Value<TextStyle>>,
    pub text_align: Option<TextAlign>,
    pub opacity: Option<f32>,
    pub shadow: Option<Value<Shadow>>,
    pub transition: Option<TransitionValue>,
}

impl Declarations {
    /// No properties.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The fill behind the box.
    #[must_use]
    pub fn fill(mut self, value: impl Into<Value<Color>>) -> Self {
        self.fill = Some(value.into());
        self
    }

    /// The colour of text and icons in the box, inherited by its
    /// children.
    #[must_use]
    pub fn text(mut self, value: impl Into<Value<Color>>) -> Self {
        self.text = Some(value.into());
        self
    }

    /// A border `width` wide in `color`.
    #[must_use]
    pub fn border(mut self, width: impl Into<Value<f32>>, color: impl Into<Value<Color>>) -> Self {
        self.border = Some(BorderValue {
            width: width.into(),
            color: color.into(),
        });
        self
    }

    /// The sides the border runs along, as CSS's per-side borders: a
    /// rule is a box with one side, a frame open at the bottom three.
    #[must_use]
    pub const fn border_sides(mut self, sides: Sides) -> Self {
        self.border_sides = Some(sides);
        self
    }

    /// The corners' radius.
    #[must_use]
    pub fn radius(mut self, value: impl Into<Value<f32>>) -> Self {
        self.radius = Some(value.into());
        self
    }

    /// Padding on every side.
    #[must_use]
    pub fn padding(mut self, value: impl Into<Value<f32>>) -> Self {
        let value = value.into();
        self.padding = [Some(value); 4];
        self
    }

    /// Padding left and right.
    #[must_use]
    pub fn padding_x(mut self, value: impl Into<Value<f32>>) -> Self {
        let value = value.into();
        self.padding[1] = Some(value);
        self.padding[3] = Some(value);
        self
    }

    /// Padding above and below.
    #[must_use]
    pub fn padding_y(mut self, value: impl Into<Value<f32>>) -> Self {
        let value = value.into();
        self.padding[0] = Some(value);
        self.padding[2] = Some(value);
        self
    }

    /// The room between children.
    #[must_use]
    pub fn gap(mut self, value: impl Into<Value<f32>>) -> Self {
        self.gap = Some(value.into());
        self
    }

    /// A fixed width.
    #[must_use]
    pub fn width(mut self, value: impl Into<Value<f32>>) -> Self {
        self.width = Some(value.into());
        self
    }

    /// The least width a box hugging its content takes, as CSS's
    /// `min-width`, though never more than the room its parent gives it:
    /// on a narrow screen it falls back to its content's width.
    #[must_use]
    pub fn min_width(mut self, value: impl Into<Value<f32>>) -> Self {
        self.min_width = Some(value.into());
        self
    }

    /// A fixed height.
    #[must_use]
    pub fn height(mut self, value: impl Into<Value<f32>>) -> Self {
        self.height = Some(value.into());
        self
    }

    /// The text style, inherited by its children.
    #[must_use]
    pub fn type_style(mut self, value: impl Into<Value<TextStyle>>) -> Self {
        self.type_style = Some(value.into());
        self
    }

    /// Where text sits across its box, inherited by its children.
    #[must_use]
    pub const fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = Some(align);
        self
    }

    /// The opacity, 0 to 1.
    #[must_use]
    pub const fn opacity(mut self, value: f32) -> Self {
        self.opacity = Some(value);
        self
    }

    /// A drop shadow.
    #[must_use]
    pub fn shadow(mut self, value: impl Into<Value<Shadow>>) -> Self {
        self.shadow = Some(value.into());
        self
    }

    /// How a change of look moves.
    #[must_use]
    pub fn transition(
        mut self,
        duration: impl Into<Value<Duration>>,
        easing: impl Into<Value<Easing>>,
    ) -> Self {
        self.transition = Some(TransitionValue {
            duration: duration.into(),
            easing: easing.into(),
        });
        self
    }

    /// Lay `over`'s properties over `self`'s: each one `over` sets wins.
    pub fn merge(&mut self, over: &Self) {
        fn take<T: Copy>(into: &mut Option<T>, from: Option<T>) {
            if from.is_some() {
                *into = from;
            }
        }
        take(&mut self.fill, over.fill);
        take(&mut self.text, over.text);
        take(&mut self.border, over.border);
        take(&mut self.border_sides, over.border_sides);
        take(&mut self.radius, over.radius);
        for (into, from) in self.padding.iter_mut().zip(over.padding) {
            take(into, from);
        }
        take(&mut self.gap, over.gap);
        take(&mut self.width, over.width);
        take(&mut self.min_width, over.min_width);
        take(&mut self.height, over.height);
        take(&mut self.type_style, over.type_style);
        take(&mut self.text_align, over.text_align);
        take(&mut self.opacity, over.opacity);
        take(&mut self.shadow, over.shadow);
        take(&mut self.transition, over.transition);
    }

    /// Every token the declarations name, with the kind each needs.
    #[must_use]
    pub fn tokens(&self) -> Vec<(Token, TokenKind)> {
        let colors = [self.fill, self.text, self.border.map(|b| b.color)];
        let mut lengths = vec![
            self.radius,
            self.gap,
            self.width,
            self.min_width,
            self.height,
        ];
        lengths.extend(self.padding);
        lengths.push(self.border.map(|b| b.width));
        let mut named: Vec<(Token, TokenKind)> = Vec::new();
        named.extend(colors.iter().flatten().filter_map(Value::token));
        named.extend(lengths.iter().flatten().filter_map(Value::token));
        named.extend(self.type_style.iter().filter_map(Value::token));
        named.extend(self.shadow.iter().filter_map(Value::token));
        if let Some(t) = self.transition {
            named.extend(t.duration.token());
            named.extend(t.easing.token());
        }
        named
    }
}
