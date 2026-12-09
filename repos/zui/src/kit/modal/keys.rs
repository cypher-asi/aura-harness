//! The modal's keys and pointer: focus moves, choices, actions, and the
//! confirm that checks every field first.

use super::{FieldKind, ModalFocus, ModalMessage, ModalProps, ModalState};
use crate::event::{Button, Key, KeyCode};
use crate::{Cx, Event};

/// A key: what it does to the modal, or `None` when it is the owner's.
pub(super) fn on_key(props: &ModalProps, state: &mut ModalState, key: Key) -> Option<ModalMessage> {
    let held = key.modifiers;
    if held.alt {
        return None;
    }
    match key.code {
        KeyCode::Escape => Some(ModalMessage::Cancel),
        KeyCode::Enter if held.ctrl || held.meta => Some(confirm(props, state)),
        KeyCode::Enter => Some(enter(props, state)),
        KeyCode::Tab if !held.ctrl => Some(step(props, state, !held.shift)),
        KeyCode::Down if !held.ctrl => Some(step(props, state, true)),
        KeyCode::Up if !held.ctrl => Some(step(props, state, false)),
        KeyCode::Left | KeyCode::Right if !held.ctrl && !held.shift => {
            sideways(props, state, key.code == KeyCode::Right)
        }
        KeyCode::Space if !held.any() => space(props, state),
        _ => None,
    }
}

/// Try to confirm: [`ModalMessage::Confirm`] when every field is good,
/// else the first bad field focused and shown.
pub(super) fn confirm(props: &ModalProps, state: &mut ModalState) -> ModalMessage {
    state.attempted = true;
    match props.first_problem() {
        Some(index) => {
            state.focus(ModalFocus::Field(index));
            ModalMessage::Focused(ModalFocus::Field(index))
        }
        None => ModalMessage::Confirm,
    }
}

/// Enter: run an action row, confirm from the last field or Confirm,
/// cancel on Cancel, else go to the next field.
fn enter(props: &ModalProps, state: &mut ModalState) -> ModalMessage {
    match state.focus {
        ModalFocus::Cancel => ModalMessage::Cancel,
        ModalFocus::Confirm => confirm(props, state),
        ModalFocus::Field(index) => {
            let kind = props.fields.get(index).map(|field| field.kind);
            if kind == Some(FieldKind::Action) {
                return ModalMessage::Action(index);
            }
            let last = (0..props.fields.len()).rev().find(|&i| props.focusable(i));
            if last.is_none_or(|last| index >= last) {
                confirm(props, state)
            } else {
                step(props, state, true)
            }
        }
    }
}

/// The focus order: the fields that take focus, Cancel, then Confirm.
fn order(props: &ModalProps) -> Vec<ModalFocus> {
    (0..props.fields.len())
        .filter(|&i| props.focusable(i))
        .map(ModalFocus::Field)
        .chain([ModalFocus::Cancel, ModalFocus::Confirm])
        .collect()
}

/// Focus the next of the [`order`] (`forward`) or the one before,
/// wrapping.
fn step(props: &ModalProps, state: &mut ModalState, forward: bool) -> ModalMessage {
    let order = order(props);
    let len = order.len();
    let next = match order.iter().position(|focus| *focus == state.focus) {
        Some(at) if forward => (at + 1) % len,
        Some(at) => (at + len - 1) % len,
        None => 0,
    };
    let focus = order.get(next).copied().unwrap_or(ModalFocus::Cancel);
    state.focus(focus);
    ModalMessage::Focused(focus)
}

/// Left or Right: cycle a choice, or go between the buttons. A text
/// field's caret is the owner's.
fn sideways(props: &ModalProps, state: &mut ModalState, forward: bool) -> Option<ModalMessage> {
    let focus = match state.focus {
        ModalFocus::Field(field) => {
            let choice = props.fields.get(field)?.kind == FieldKind::Choice;
            return choice.then_some(ModalMessage::Cycle { field, forward });
        }
        ModalFocus::Cancel if forward => ModalFocus::Confirm,
        ModalFocus::Confirm if !forward => ModalFocus::Cancel,
        other => other,
    };
    state.focus(focus);
    Some(ModalMessage::Focused(focus))
}

/// Space: the next value of a choice, an action row or a button pressed.
fn space(props: &ModalProps, state: &mut ModalState) -> Option<ModalMessage> {
    match state.focus {
        ModalFocus::Cancel => Some(ModalMessage::Cancel),
        ModalFocus::Confirm => Some(confirm(props, state)),
        ModalFocus::Field(field) => match props.fields.get(field)?.kind {
            FieldKind::Choice => Some(ModalMessage::Cycle {
                field,
                forward: true,
            }),
            FieldKind::Action => Some(ModalMessage::Action(field)),
            FieldKind::Text | FieldKind::Secret => None,
        },
    }
}

/// A pointer event: the buttons track it, and a press on a field row
/// focuses it, running an action row.
pub(super) fn on_pointer(
    props: &ModalProps,
    state: &mut ModalState,
    event: &Event,
    cx: &Cx<'_>,
) -> Option<ModalMessage> {
    let cancel = cx.child(&props.cancel_key()).bounds;
    if state.cancel.handle(event, cancel).is_some() {
        return Some(ModalMessage::Cancel);
    }
    let confirm_at = cx.child(&props.confirm_key()).bounds;
    if state.confirm.handle(event, confirm_at).is_some() {
        return Some(confirm(props, state));
    }
    let Event::PointerDown {
        at,
        button: Button::Primary,
    } = event
    else {
        return None;
    };
    let index = (0..props.fields.len())
        .find(|&i| cx.child(&props.field_key(i)).bounds.contains(*at))
        .filter(|&i| props.focusable(i))?;
    state.focus(ModalFocus::Field(index));
    if props.fields.get(index)?.kind == FieldKind::Action {
        return Some(ModalMessage::Action(index));
    }
    Some(ModalMessage::Focused(ModalFocus::Field(index)))
}
