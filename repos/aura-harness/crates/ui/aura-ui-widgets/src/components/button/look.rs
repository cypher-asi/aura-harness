//! The button as zui's: its node ([`Button::node`]), the kit's button
//! tree with its classes, variants and states, and its look resolved
//! from the kit's button rules over the aura theme's colours
//! ([`Button::style`]). Its words and glyphs stay its own (a terminal
//! writes them in the cells it worked out); its colours are the rules'.

use super::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::themes::Theme;
use crate::zui_look::TermColors;
use ratatui::style::Style;
use zui::kit::{button as kit_button, icon_button};
use zui::style::token::{COLOR_SUCCESS, COLOR_SURFACE_HOVER, COLOR_TEXT, COLOR_TEXT_MUTED};
use zui::style::{ComputedStyle, StyleSheet, TokenValue, Tokens};
use zui::{Node, State};

impl Button {
    /// The button as a zui node keyed `key`: the kit's `button`, its
    /// size's variant, `icon` when it shows a glyph alone and the icon
    /// button's class when square, lit under the pointer (`Hover`) and
    /// in the accent once done (`Done`), showing what it writes.
    #[must_use]
    pub fn node(&self, key: &str, hosted: bool) -> Node {
        let size = match self.size {
            ButtonSize::Square | ButtonSize::Small => kit_button::SMALL,
            ButtonSize::Large => kit_button::LARGE,
        };
        let content = match &self.content {
            ButtonContent::Icon(_) | ButtonContent::Mark(_, None) => kit_button::ICON,
            _ => kit_button::LABEL,
        };
        let node = Node::row()
            .key(key)
            .class(kit_button::CLASS)
            .variant(size)
            .variant_if(kit_button::ICON_ONLY, self.is_icon_only())
            .state(State::Hover, self.hovered)
            .state(State::Done, self.done)
            .child(Node::text(self.text(hosted)).class(content));
        if self.size == ButtonSize::Square {
            node.class(icon_button::CLASS)
        } else {
            node
        }
    }

    /// Its style: its node's look under the kit's button rules in
    /// `theme`'s colours (muted at rest; the item gray on the hover fill
    /// under the pointer; the accent once done), with its
    /// [`Self::mark`].
    #[must_use]
    pub fn style(&self, theme: &Theme) -> Style {
        self.marked(look(&self.node("", false), theme))
    }
}

/// The colours the button rules name, from `theme`.
fn tokens(theme: &Theme, colors: &mut TermColors) -> Tokens {
    let c = &theme.colors;
    [
        (COLOR_TEXT_MUTED, c.muted),
        (COLOR_TEXT, c.list_primary),
        (COLOR_SURFACE_HOVER, c.surface_hover),
        (COLOR_SUCCESS, c.success),
    ]
    .into_iter()
    .fold(Tokens::new(), |tokens, (token, color)| {
        tokens.with(token, TokenValue::Color(colors.color(color)))
    })
}

/// The kit's button and icon button rules, made once a thread.
fn with_rules<T>(f: impl FnOnce(&StyleSheet) -> T) -> T {
    thread_local! {
        static RULES: StyleSheet = {
            let mut sheet = zui::kit::button::rules();
            sheet.extend(&zui::kit::icon_button::rules());
            sheet
        };
    }
    RULES.with(f)
}

/// The terminal look of `node` in `theme`: the text colour of its rules,
/// on their fill when they give one.
fn look(node: &Node, theme: &Theme) -> Style {
    let mut colors = TermColors::default();
    let tokens = tokens(theme, &mut colors);
    let computed = with_rules(|sheet| {
        let declarations = sheet.cascade(&node.classes, &node.variants, node.states);
        ComputedStyle::compute(&declarations, &tokens, &ComputedStyle::default())
    });
    let style = Style::default().fg(colors.term(computed.text));
    match computed.fill {
        Some(fill) => style.bg(colors.term(fill)),
        None => style,
    }
}
