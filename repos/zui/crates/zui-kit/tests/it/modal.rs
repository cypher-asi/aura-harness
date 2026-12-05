//! The modal through the kit's default theme: it renders as a card of
//! its fields and buttons, references only tokens the theme has, and its
//! keys confirm, refuse and cancel as every dialog's do.

use std::time::Instant;
use zui::event::KeyCode;
use zui::geom::Rect;
use zui::layout::MonoMeasure;
use zui::{render, Component, Cx, Event, ViewCx};
use zui_kit::modal::REQUIRED;
use zui_kit::theme::theme;
use zui_kit::{Modal, ModalField, ModalFocus, ModalMessage, ModalProps, ModalState};

fn props() -> ModalProps {
    ModalProps::new(
        "new-workflow",
        "New workflow",
        vec![ModalField::text("Name").required().placeholder("lint")],
        "Create",
    )
}

#[test]
fn the_default_theme_styles_the_modal_with_tokens_it_has() {
    let theme = theme();
    assert!(theme.check().is_empty(), "{:?}", theme.check());
    let props = props();
    let state = ModalState::default();
    let view = Modal::view(&props, &state, &ViewCx::new(Instant::now(), &theme));
    let frame = render(
        &view,
        &theme,
        Rect::new(0.0, 0.0, 40.0, 12.0),
        &MonoMeasure::CELLS,
    );
    let texts = frame.list.texts();
    for text in ["NEW WORKFLOW", "› ", "Name", "lint", "Cancel", "Create"] {
        assert!(texts.contains(&text), "{text:?} in {texts:?}");
    }
    assert!(frame.has(&props.confirm_key()) && frame.has(&props.cancel_key()));
}

#[test]
fn enter_refuses_an_empty_required_name_then_confirms_once_it_is_typed() {
    let theme = theme();
    let cx = Cx::new(Instant::now(), Rect::default(), &theme);
    let mut props = props();
    let mut state = ModalState::default();
    let enter = Event::key(KeyCode::Enter);
    assert_eq!(
        Modal::update(&props, &mut state, &enter, &cx),
        Some(ModalMessage::Focused(ModalFocus::Field(0)))
    );
    let view = Modal::view(&props, &state, &ViewCx::new(Instant::now(), &theme));
    let frame = render(
        &view,
        &theme,
        Rect::new(0.0, 0.0, 40.0, 12.0),
        &MonoMeasure::CELLS,
    );
    assert!(frame.list.texts().contains(&REQUIRED));

    props.fields[0].value = zui_kit::TextInputState::with_text("lint");
    assert_eq!(
        Modal::update(&props, &mut state, &enter, &cx),
        Some(ModalMessage::Confirm)
    );
    let escape = Event::key(KeyCode::Escape);
    assert_eq!(
        Modal::update(&props, &mut state, &escape, &cx),
        Some(ModalMessage::Cancel)
    );
}
