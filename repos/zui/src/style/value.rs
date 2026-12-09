//! [`Value`]: what a declaration sets a property to, a token or a
//! literal.

use super::token::{Shadow, TextStyle, Token, TokenKind, TokenValue, Tokens};
use crate::geom::Color;
use crate::motion::Easing;
use std::time::Duration;

/// A property's value: a token the theme resolves, or a literal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<T> {
    Token(Token),
    Literal(T),
}

/// A type a token can hold.
pub trait FromToken: Sized + Copy {
    /// The kind of token that holds it.
    const KIND: TokenKind;

    /// The value `value` holds, when it is of this kind.
    fn from_token(value: &TokenValue) -> Option<Self>;
}

impl<T: FromToken> Value<T> {
    /// The value, with tokens read from `tokens`; `None` for a token
    /// that isn't set or holds another kind.
    #[must_use]
    pub fn resolve(&self, tokens: &Tokens) -> Option<T> {
        match self {
            Self::Literal(value) => Some(*value),
            Self::Token(token) => tokens.get(*token).and_then(T::from_token),
        }
    }

    /// The token it names, if it names one, with the kind it needs.
    #[must_use]
    pub const fn token(&self) -> Option<(Token, TokenKind)> {
        match self {
            Self::Token(token) => Some((*token, T::KIND)),
            Self::Literal(_) => None,
        }
    }
}

macro_rules! from_token {
    ($ty:ty, $kind:ident) => {
        impl FromToken for $ty {
            const KIND: TokenKind = TokenKind::$kind;

            fn from_token(value: &TokenValue) -> Option<Self> {
                match value {
                    TokenValue::$kind(v) => Some(*v),
                    _ => None,
                }
            }
        }

        impl From<Token> for Value<$ty> {
            fn from(token: Token) -> Self {
                Self::Token(token)
            }
        }

        impl From<$ty> for Value<$ty> {
            fn from(value: $ty) -> Self {
                Self::Literal(value)
            }
        }
    };
}

from_token!(Color, Color);
from_token!(f32, Length);
from_token!(TextStyle, Type);
from_token!(Shadow, Shadow);
from_token!(Duration, Duration);
from_token!(Easing, Easing);
