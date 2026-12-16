//! The plan's actions' node tree: an offer row per paid plan, then the
//! question, the row of buttons and the status line, under one column
//! keyed [`actions_key`]. Every button is a zui kit [`Button`] keyed
//! [`action_key`], offers first.

use super::view::{cell, fit, lines};
use super::{
    action_key, actions_key, ActionButton, Offer, PlanActions, Tone, LABEL_COLUMNS, VALUE_COLUMNS,
};
use unicode_width::UnicodeWidthStr;
use zui::behavior::Interaction;
use zui::kit::{Button, ButtonProps};
use zui::{Component, Node, State, ViewCx};

/// The actions in `room` columns.
pub(super) fn view(actions: &PlanActions, room: usize, cx: &ViewCx<'_>) -> Node {
    let mut nodes: Vec<Node> = actions
        .offers
        .iter()
        .enumerate()
        .map(|(index, offer)| offer_row(offer, button(actions, index, cx), room))
        .collect();
    if let Some(prompt) = &actions.prompt {
        nodes.extend(lines(prompt, room, Tone::Plain));
    }
    if !actions.buttons.is_empty() {
        let first = actions.offers.len();
        let buttons = (first..first + actions.buttons.len()).map(|i| button(actions, i, cx));
        nodes.push(Node::row().class("billing-buttons").children(buttons));
    }
    if let Some((status, tone)) = &actions.status {
        nodes.extend(lines(status, room, *tone));
    }
    Node::column()
        .key(actions_key())
        .class("billing-actions")
        .children(nodes)
}

/// Button `index`, picked and hovered as `actions` says.
fn button(actions: &PlanActions, index: usize, cx: &ViewCx<'_>) -> Node {
    let shown = actions.button(index).cloned().unwrap_or_default();
    let props = ButtonProps {
        disabled: shown.disabled,
        selected: actions.picked == Some(index),
        ..ButtonProps::label(action_key(index), shown.label)
    };
    Button::view(&props, &Interaction::default(), cx).state(
        State::Hover,
        actions.hovered == Some(index) && !shown.disabled,
    )
}

/// Columns `button` takes: its words and a column each side.
fn button_columns(button: &ActionButton) -> usize {
    button.label.width() + 2
}

/// The plan's name in the label column, its price, its credits muted and
/// its button, the texts cut so the button stays on the page.
fn offer_row(offer: &Offer, button: Node, room: usize) -> Node {
    let rest = room.saturating_sub(LABEL_COLUMNS + 1);
    let after = rest.saturating_sub(button_columns(&offer.button) + 1);
    let price_room = VALUE_COLUMNS.min(after);
    let credits_room = VALUE_COLUMNS.min(after.saturating_sub(price_room + 1));
    let mut row = Node::row().class("billing-row").child(cell(
        fit(&offer.name, LABEL_COLUMNS),
        "billing-label",
        Tone::Plain,
    ));
    if price_room > 0 {
        row = row.child(cell(
            fit(&offer.price, price_room),
            "billing-value",
            Tone::Plain,
        ));
    }
    if credits_room > 0 {
        row = row.child(cell(
            fit(&offer.credits, credits_room),
            "billing-detail",
            Tone::Muted,
        ));
    }
    row.child(button)
}
