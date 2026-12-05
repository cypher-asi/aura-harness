//! [`Theme`]: tokens and a style sheet. Day, night and the palettes are
//! token swaps over one sheet; an app's look is rules over the kit's.

use super::computed::ComputedStyle;
use super::selector::StateSet;
use super::sheet::StyleSheet;
use super::token::{Token, TokenKind, Tokens};
use super::value::FromToken;

/// A token a rule names that the theme doesn't set, or sets to another
/// kind of value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingToken {
    pub token: Token,
    /// The kind the rule needs
    pub kind: TokenKind,
    /// The class of the rule that names it
    pub class: &'static str,
}

/// Tokens and the rules that use them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Theme {
    pub name: String,
    pub tokens: Tokens,
    pub sheet: StyleSheet,
}

impl Theme {
    /// A theme called `name` of `tokens` and `sheet`.
    #[must_use]
    pub fn new(name: impl Into<String>, tokens: Tokens, sheet: StyleSheet) -> Self {
        Self {
            name: name.into(),
            tokens,
            sheet,
        }
    }

    /// A theme called `name`: `self` with `tokens` set over its own and
    /// `sheet`'s rules after its own, so they win ties.
    #[must_use]
    pub fn extend(&self, name: impl Into<String>, tokens: &Tokens, sheet: &StyleSheet) -> Self {
        let mut out = self.clone();
        out.name = name.into();
        out.tokens.extend(tokens);
        out.sheet.extend(sheet);
        out
    }

    /// The value of `token`, if it is set and of type `T`.
    #[must_use]
    pub fn token<T: FromToken>(&self, token: Token) -> Option<T> {
        self.tokens.get(token).and_then(T::from_token)
    }

    /// The look of a node of `classes`, `variants` and `states` under a
    /// parent of look `parent`.
    #[must_use]
    pub fn resolve(
        &self,
        classes: &[&'static str],
        variants: &[&'static str],
        states: StateSet,
        parent: &ComputedStyle,
    ) -> ComputedStyle {
        let declarations = self.sheet.cascade(classes, variants, states);
        ComputedStyle::compute(&declarations, &self.tokens, parent)
    }

    /// Every token a rule names that the theme doesn't hold as the kind
    /// the rule needs, once each per class.
    #[must_use]
    pub fn check(&self) -> Vec<MissingToken> {
        let mut missing: Vec<MissingToken> = Vec::new();
        for rule in self.sheet.rules() {
            for (token, kind) in rule.declarations.tokens() {
                let held = self.tokens.get(token).map(super::TokenValue::kind);
                if held == Some(kind) {
                    continue;
                }
                let found = MissingToken {
                    token,
                    kind,
                    class: rule.selector.class_name(),
                };
                if !missing.contains(&found) {
                    missing.push(found);
                }
            }
        }
        missing
    }
}
