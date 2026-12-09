use super::*;
use crate::geom::Rect;
use crate::layout::MonoMeasure;
use crate::{Frame, State, Theme};
use std::time::Instant;

const AREA: Rect = Rect::new(0.0, 0.0, 30.0, 10.0);

fn theme() -> Theme {
    Theme::new("test", crate::kit::theme::tokens(), rules())
}

/// Copy, a disabled Cut, Paste, a disabled Delete.
fn props() -> MenuProps {
    MenuProps::new(
        "menu",
        vec![
            MenuItem::new("Copy").shortcut("Ctrl+C"),
            MenuItem::new("Cut").disabled(true),
            MenuItem::new("Paste").shortcut("Ctrl+V"),
            MenuItem::new("Delete").disabled(true),
        ],
    )
}

fn frame(props: &MenuProps, state: &MenuState) -> Frame {
    let theme = theme();
    let cx = ViewCx::new(Instant::now(), &theme);
    crate::render_component::<Menu>(props, state, &cx, AREA, &MonoMeasure::CELLS)
}

/// Feed `event` with the frame drawn now, as an app does.
fn send(props: &MenuProps, state: &mut MenuState, event: &Event) -> Option<MenuMessage> {
    let theme = theme();
    let frame = frame(props, state);
    let cx = Cx::new(Instant::now(), frame.bounds(&props.key), &theme).with_frame(&frame);
    Menu::update(props, state, event, &cx)
}

fn key(props: &MenuProps, state: &mut MenuState, code: KeyCode) -> Option<MenuMessage> {
    send(props, state, &Event::key(code))
}

fn click(props: &MenuProps, state: &mut MenuState, index: usize) -> Option<MenuMessage> {
    let at = frame(props, state).bounds(&props.item_key(index)).center();
    send(props, state, &Event::press(at));
    send(props, state, &Event::release(at))
}

#[test]
fn down_and_up_skip_disabled_items_and_wrap() {
    let props = props();
    let mut state = MenuState::default();
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(state.highlighted, Some(0));
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(state.highlighted, Some(2));
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(state.highlighted, Some(0));
    key(&props, &mut state, KeyCode::Up);
    assert_eq!(state.highlighted, Some(2));
    let mut fresh = MenuState::default();
    key(&props, &mut fresh, KeyCode::Up);
    assert_eq!(fresh.highlighted, Some(2));
}

#[test]
fn a_menu_of_disabled_items_highlights_none() {
    let props = MenuProps::new("menu", vec![MenuItem::new("Cut").disabled(true)]);
    let mut state = MenuState::default();
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(state.highlighted, None);
    assert_eq!(key(&props, &mut state, KeyCode::Enter), None);
    let empty = MenuProps::new("menu", Vec::new());
    assert_eq!(key(&empty, &mut state, KeyCode::Up), None);
}

#[test]
fn enter_chooses_the_highlighted_item_and_escape_dismisses() {
    let props = props();
    let mut state = MenuState::default();
    assert_eq!(key(&props, &mut state, KeyCode::Enter), None);
    key(&props, &mut state, KeyCode::Down);
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(
        key(&props, &mut state, KeyCode::Enter),
        Some(MenuMessage::Chose(2))
    );
    assert_eq!(
        key(&props, &mut state, KeyCode::Escape),
        Some(MenuMessage::Dismissed)
    );
}

#[test]
fn hovering_highlights_and_a_click_chooses_enabled_items_only() {
    let props = props();
    let mut state = MenuState::default();
    let over = frame(&props, &state).bounds(&props.item_key(2)).center();
    send(&props, &mut state, &Event::PointerMove(over));
    assert_eq!(state.highlighted, Some(2));
    assert_eq!(click(&props, &mut state, 0), Some(MenuMessage::Chose(0)));
    assert_eq!(click(&props, &mut state, 1), None);
    assert_eq!(state.highlighted, Some(0));
}

#[test]
fn its_view_names_classes_and_states_only() {
    let props = props();
    let mut state = MenuState::default();
    key(&props, &mut state, KeyCode::Down);
    let theme = theme();
    let view = Menu::view(&props, &state, &ViewCx::new(Instant::now(), &theme));
    assert_eq!(view.classes, ["menu"]);
    let items = &view.children;
    assert!(items.iter().all(|item| item.classes == ["menu-item"]));
    assert_eq!(items[0].key, Some(Key::from("menu/0")));
    assert!(items[0].is(State::Selected));
    assert!(items[1].is(State::Disabled) && !items[1].is(State::Selected));
    assert_eq!(items[0].children[1].classes, ["menu-shortcut"]);
    assert_eq!(items[1].children.len(), 1);
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}

#[test]
fn a_menu_of_short_items_is_as_wide_as_the_theme_says_while_it_fits() {
    let theme = theme();
    let props = MenuProps::new("menu", vec![MenuItem::new("Go")]);
    let state = MenuState::default();
    let cx = ViewCx::new(Instant::now(), &theme);
    let root = crate::Node::stack().child(Menu::view(&props, &state, &cx));
    let wide = crate::render(&root, &theme, AREA, &MonoMeasure::CELLS);
    assert_eq!(wide.bounds(&props.key).w, 24.0);
    let narrow = Rect::new(0.0, 0.0, 10.0, 10.0);
    let narrow = crate::render(&root, &theme, narrow, &MonoMeasure::CELLS);
    assert_eq!(narrow.bounds(&props.key).w, 10.0, "the screen's width");
}
