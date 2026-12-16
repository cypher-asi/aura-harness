//! The form panel's node tree.

use super::style::{CLASS, FACT, FACT_LABEL, FACT_VALUE};
use super::{Fact, FormPanelProps};
use crate::component::Justify;
use crate::kit::button::{DIALOG, PRIMARY};
use crate::kit::modal::{field_row, BUTTONS, GAP, STATUS};
use crate::kit::{Button, ButtonProps, ButtonSize, ModalState};
use crate::{Component, Node, ViewCx};

/// The `form-panel` column: its facts, the modal's field rows, the
/// status, a gap and the buttons. Keyed as the modal's body is, so a
/// host finds its parts by the modal's keys.
pub(super) fn view(props: &FormPanelProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
    let form = &props.form;
    let column = props
        .facts
        .iter()
        .map(|fact| fact.label.chars().count())
        .max()
        .unwrap_or(0);
    let facts = props
        .facts
        .iter()
        .enumerate()
        .map(|(index, fact)| fact_row(props, (index, column), fact));
    let fields = form
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| field_row(form, state, index, field));
    let status = form.status.as_ref().map(|status| {
        Node::text(status.clone())
            .key(form.key.child("status"))
            .class(STATUS)
    });
    Node::column()
        .key(form.body_key())
        .class(CLASS)
        .children(facts)
        .children(fields)
        .children(status)
        .child(Node::column().class(GAP))
        .child(buttons(props, state, cx))
}

/// Fact `index`: its label, padded to `column` chars so the values line
/// up, then its value in its tone.
fn fact_row(props: &FormPanelProps, (index, column): (usize, usize), fact: &Fact) -> Node {
    let label = format!("{:<column$}", fact.label);
    Node::row()
        .key(props.fact_key(index))
        .class(FACT)
        .child(Node::text(label).class(FACT_LABEL))
        .child(
            Node::text(fact.value.clone())
                .class(FACT_VALUE)
                .variant(fact.tone.variant()),
        )
}

/// The buttons at the end: Cancel, then the primary Save, both disabled
/// while nothing changed.
fn buttons(props: &FormPanelProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
    let form = &props.form;
    let disabled = !props.changed;
    let button = |key, label: &str, variants| ButtonProps {
        size: ButtonSize::Large,
        variants,
        disabled,
        ..ButtonProps::label(key, label)
    };
    let cancel = button(form.cancel_key(), &form.cancel, vec![DIALOG]);
    let confirm = button(form.confirm_key(), &form.confirm, vec![DIALOG, PRIMARY]);
    Node::row()
        .key(form.buttons_key())
        .class(BUTTONS)
        .justify(Justify::End)
        .child(Button::view(&cancel, &state.cancel, cx))
        .child(Button::view(&confirm, &state.confirm, cx))
}
