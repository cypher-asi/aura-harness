//! The modal's node tree.

use super::style::{
    BODY, BUTTONS, CARET, CLASS, DETAIL, ERROR, FIELD, GAP, LABEL, MARKER, PLACEHOLDER, SELECTION,
    STATUS, TITLE, VALUE,
};
use super::{FieldKind, ModalField, ModalFocus, ModalProps, ModalState};
use crate::component::{CrossAlign, Cursor, Justify};
use crate::kit::button::{DIALOG, PRIMARY};
use crate::kit::{Button, ButtonProps, ButtonSize};
use crate::{Component, Node, State, StateSet, ViewCx};

/// The `modal` card: its title, then its [`body`].
pub(super) fn view(props: &ModalProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(&props.key)
        .class(CLASS)
        .child(
            Node::text(props.title.clone())
                .key(props.key.child("title"))
                .class(TITLE),
        )
        .child(body(props, state, cx))
}

/// The `modal-body`: each field, the status, a gap and the buttons.
pub(super) fn body(props: &ModalProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
    let fields = props
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| field_row(props, state, index, field));
    let status = props.status.as_ref().map(|status| {
        Node::text(status.clone())
            .key(props.key.child("status"))
            .class(STATUS)
    });
    Node::column()
        .key(props.body_key())
        .class(BODY)
        .children(fields)
        .children(status)
        .child(Node::column().class(GAP))
        .child(buttons(props, state, cx))
}

/// Field `index`: a `modal-field` of its label row (a `›` marker while
/// focused), its value but for an action row, then its detail and the
/// problem a confirm found.
pub(crate) fn field_row(
    props: &ModalProps,
    state: &ModalState,
    index: usize,
    field: &ModalField,
) -> Node {
    let focused = state.focus == ModalFocus::Field(index);
    let states = StateSet::EMPTY
        .set(State::Focused, focused)
        .set(State::Disabled, field.disabled);
    let marker = if focused { "› " } else { "  " };
    let label = Node::row()
        .key(props.field_key(index).child("label"))
        .class(LABEL)
        .states(states)
        .child(Node::text(marker).class(MARKER))
        .child(Node::text(field.label.clone()));
    let cursor = if field.kind.is_text() {
        Cursor::Text
    } else {
        Cursor::Pointer
    };
    let value = (field.kind != FieldKind::Action).then(|| {
        Node::row()
            .key(props.value_key(index))
            .class(VALUE)
            .variant(field.kind.variant())
            .states(states)
            .align(CrossAlign::Center)
            .clip()
            .children(keyed(&props.value_key(index), value_parts(field, focused)))
    });
    let detail = field
        .detail
        .as_ref()
        .map(|detail| Node::text(detail.clone()).class(DETAIL));
    let problem = field
        .problem(state.attempted)
        .map(|problem| Node::text(problem).class(ERROR));
    Node::column()
        .key(props.field_key(index))
        .class(FIELD)
        .variant(field.kind.variant())
        .states(states)
        .hit(cursor)
        .child(label)
        .children(value)
        .children(detail)
        .children(problem)
}

/// `parts` keyed `<key>/0`, `<key>/1`... in order, so a host finds where
/// the text starts.
fn keyed(key: &crate::Key, parts: Vec<Node>) -> Vec<Node> {
    parts
        .into_iter()
        .enumerate()
        .map(|(index, part)| part.key(key.child(index)))
        .collect()
}

/// What a value row shows: a choice between `‹ ›`, or the text, the
/// selection lit, or the char at the caret lit while focused; a secret's
/// chars as dots; the placeholder while empty.
fn value_parts(field: &ModalField, focused: bool) -> Vec<Node> {
    if field.kind == FieldKind::Choice {
        return vec![Node::text(format!("‹ {} ›", field.value.text))];
    }
    let secret = field.kind == FieldKind::Secret;
    let shown = |text: &str| {
        if secret {
            "•".repeat(text.chars().count())
        } else {
            text.to_string()
        }
    };
    let value = &field.value;
    if value.is_empty() {
        let caret = focused.then(|| Node::text(" ").class(CARET));
        let placeholder = Node::text(field.placeholder.clone()).class(PLACEHOLDER);
        return caret.into_iter().chain([placeholder]).collect();
    }
    if !focused {
        return vec![Node::text(shown(&value.text))];
    }
    let (before, selected, after) = value.pieces();
    if !selected.is_empty() {
        return vec![
            Node::text(shown(before)),
            Node::text(shown(selected)).class(SELECTION),
            Node::text(shown(after)),
        ];
    }
    let mut rest = after.chars();
    let under = rest
        .next()
        .map_or_else(|| " ".to_string(), |c| shown(&c.to_string()));
    vec![
        Node::text(shown(before)),
        Node::text(under).class(CARET),
        Node::text(shown(rest.as_str())),
    ]
}

/// The `modal-buttons` row, at the end: Cancel, then the primary Confirm.
fn buttons(props: &ModalProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
    let button = |key, label: &str, variants| ButtonProps {
        size: ButtonSize::Large,
        variants,
        ..ButtonProps::label(key, label)
    };
    let cancel = button(props.cancel_key(), &props.cancel, vec![DIALOG]);
    let confirm = button(props.confirm_key(), &props.confirm, vec![DIALOG, PRIMARY]);
    Node::row()
        .key(props.buttons_key())
        .class(BUTTONS)
        .justify(Justify::End)
        .child(Button::view(&cancel, &state.cancel, cx))
        .child(Button::view(&confirm, &state.confirm, cx))
}
