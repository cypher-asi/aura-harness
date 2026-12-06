//! Tokens: named values (colours, lengths, type styles, shadows,
//! durations, easings), as CSS custom properties are. The well-known
//! names are constants here; an app adds its own with [`Token::new`].

use crate::geom::{Color, Point};
use crate::motion::Easing;
use std::collections::BTreeMap;
use std::time::Duration;

/// A token's name, such as `color.accent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Token(&'static str);

impl Token {
    /// The token called `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// The font family a text style is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Family {
    /// Monospace: code, the terminal grid, labels on it
    #[default]
    Mono,
    /// Proportional: prose
    Sans,
}

/// How heavy a text style's strokes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weight {
    #[default]
    Regular,
    Medium,
    Bold,
}

/// A text style: a step of the type scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The font size, in the backend's units
    pub size: f32,
    /// The line's height, as a multiple of the size
    pub line: f32,
    pub family: Family,
    pub weight: Weight,
    /// Whether the text is set in capitals
    pub caps: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 1.0,
            line: 1.0,
            family: Family::Mono,
            weight: Weight::Regular,
            caps: false,
        }
    }
}

/// A drop shadow.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shadow {
    pub offset: Point,
    pub blur: f32,
    pub color: Color,
}

/// A token's value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TokenValue {
    Color(Color),
    Length(f32),
    Type(TextStyle),
    Shadow(Shadow),
    Duration(Duration),
    Easing(Easing),
}

/// What kind of value a token holds, for [`crate::style::Theme::check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Color,
    Length,
    Type,
    Shadow,
    Duration,
    Easing,
}

impl TokenValue {
    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        match self {
            Self::Color(_) => TokenKind::Color,
            Self::Length(_) => TokenKind::Length,
            Self::Type(_) => TokenKind::Type,
            Self::Shadow(_) => TokenKind::Shadow,
            Self::Duration(_) => TokenKind::Duration,
            Self::Easing(_) => TokenKind::Easing,
        }
    }
}

/// A set of tokens and their values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tokens {
    values: BTreeMap<Token, TokenValue>,
}

impl Tokens {
    /// No tokens.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `self` with `token` set to `value`.
    #[must_use]
    pub fn with(mut self, token: Token, value: TokenValue) -> Self {
        self.set(token, value);
        self
    }

    /// Set `token` to `value`.
    pub fn set(&mut self, token: Token, value: TokenValue) {
        self.values.insert(token, value);
    }

    /// The value of `token`, if set.
    #[must_use]
    pub fn get(&self, token: Token) -> Option<&TokenValue> {
        self.values.get(&token)
    }

    /// Every token of `other` set over `self`'s.
    pub fn extend(&mut self, other: &Self) {
        for (token, value) in &other.values {
            self.values.insert(*token, *value);
        }
    }

    /// Every token and its value, by name.
    pub fn iter(&self) -> impl Iterator<Item = (Token, &TokenValue)> {
        self.values.iter().map(|(token, value)| (*token, value))
    }
}

macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident = $text:literal;)*) => {
        $($(#[$doc])* pub const $name: Token = Token::new($text);)*
        /// Every well-known token.
        pub const WELL_KNOWN: &[Token] = &[$($name),*];
    };
}

tokens! {
    /// The page behind everything
    COLOR_BACKGROUND = "color.background";
    /// A raised surface: a card, a popup, a bar
    COLOR_SURFACE = "color.surface";
    /// A surface under the pointer
    COLOR_SURFACE_HOVER = "color.surface-hover";
    /// Body text
    COLOR_TEXT = "color.text";
    /// Secondary text, icons at rest
    COLOR_TEXT_MUTED = "color.text-muted";
    /// Hints and rules
    COLOR_TEXT_FAINT = "color.text-faint";
    /// The accent: selection, focus, the shown tab
    COLOR_ACCENT = "color.accent";
    /// Ink on the accent
    COLOR_ON_ACCENT = "color.on-accent";
    /// Borders and dividers
    COLOR_BORDER = "color.border";
    COLOR_SUCCESS = "color.success";
    COLOR_WARNING = "color.warning";
    COLOR_ERROR = "color.error";
    /// A selected row's fill
    COLOR_SELECTION = "color.selection";
    /// Ink on a selected row
    COLOR_ON_SELECTION = "color.on-selection";
    SPACE_XS = "space.xs";
    SPACE_S = "space.s";
    SPACE_M = "space.m";
    SPACE_L = "space.l";
    /// A button's and an icon box's corners
    RADIUS_BUTTON = "radius.button";
    /// A card's and a popup's corners
    RADIUS_CARD = "radius.card";
    /// A border's width
    BORDER_WIDTH = "border.width";
    /// An icon's side
    SIZE_ICON = "size.icon";
    /// An icon button's square
    SIZE_ICON_BUTTON = "size.icon-button";
    /// A list row's height
    SIZE_ROW = "size.row";
    /// A text input's height
    SIZE_INPUT = "size.input";
    /// The least width of a menu, so a menu of short labels is still a
    /// card rather than a sliver
    SIZE_MENU_MIN_WIDTH = "size.menu-min-width";
    TYPE_BODY = "type.body";
    TYPE_LABEL = "type.label";
    TYPE_HEADING = "type.heading";
    TYPE_CODE = "type.code";
    TYPE_PROSE = "type.prose";
    SHADOW_POPUP = "shadow.popup";
    /// Every fold, slide and zoom: 150 ms by default
    DURATION_FOLD = "duration.fold";
    /// How long a copy button shows it copied
    DURATION_COPIED = "duration.copied";
    /// How long a hover waits before a tooltip shows
    DURATION_TOOLTIP_DELAY = "duration.tooltip-delay";
    /// The standard curve: cubic ease-out by default
    EASING_STANDARD = "easing.standard";
}
