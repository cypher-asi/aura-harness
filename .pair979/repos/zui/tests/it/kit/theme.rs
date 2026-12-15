//! The kit's default theme: every token its rules name exists, every rule
//! belongs to a component, and components render through it.

use std::time::Instant;
use zui::geom::{Point, Rect};
use zui::kit::{self, theme};
use zui::kit::{Button, ButtonProps, ListRow, ListRowProps, Menu, MenuItem, MenuProps};
use zui::layout::MonoMeasure;
use zui::{render, Component, Key, ViewCx};

/// The class every component's rules start with.
const COMPONENT_CLASSES: &[&str] = &[
    kit::button::CLASS,
    kit::icon_button::CLASS,
    kit::copy_button::CLASS,
    kit::collapsible::CLASS,
    kit::divider::CLASS,
    kit::list_row::CLASS,
    kit::list_heading::CLASS,
    kit::list::CLASS,
    kit::menu::CLASS,
    kit::panel::CLASS,
    kit::tabs::CLASS,
    kit::tabs::TAB,
    kit::popup::CLASS,
    kit::tooltip::CLASS,
    kit::text_input::CLASS,
    kit::text_area::CLASS,
    kit::modal::CLASS,
    kit::form_panel::CLASS,
    kit::text_input::SELECTION,
    kit::text_input::CARET,
];

const AREA: Rect = Rect::new(0.0, 0.0, 40.0, 10.0);

#[test]
fn every_token_the_kits_rules_name_exists() {
    let missing = theme().check();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn every_rule_belongs_to_a_component() {
    for rule in theme().sheet.rules() {
        let class = rule.selector.class_name();
        assert!(
            COMPONENT_CLASSES
                .iter()
                .any(|prefix| class == *prefix || class.starts_with(&format!("{prefix}-"))),
            "rule for `{class}` belongs to no component"
        );
    }
}

#[test]
fn a_button_renders_its_label_and_hit_region() {
    let theme = theme();
    let props = ButtonProps::label("ok", "OK");
    let view = Button::view(
        &props,
        &Default::default(),
        &ViewCx::new(Instant::now(), &theme),
    );
    let frame = render(&view, &theme, AREA, &MonoMeasure::CELLS);
    assert_eq!(frame.list.texts(), ["OK"]);
    assert_eq!(frame.hit(Point::new(1.0, 0.5)), Some(&Key::from("ok")));
}

#[test]
fn a_menu_and_a_row_render_their_texts() {
    let theme = theme();
    let cx = ViewCx::new(Instant::now(), &theme);
    let row = ListRowProps {
        key: Key::from("row"),
        name: "main.rs".into(),
        ..ListRowProps::default()
    };
    let frame = render(
        &ListRow::view(&row, &Default::default(), &cx),
        &theme,
        AREA,
        &MonoMeasure::CELLS,
    );
    assert!(frame.list.texts().contains(&"main.rs"));
    let items = ["Open", "Close"]
        .into_iter()
        .map(|label| MenuItem {
            label: label.into(),
            ..MenuItem::default()
        })
        .collect();
    let menu = MenuProps::new("menu", items);
    let frame = render(
        &Menu::view(&menu, &Default::default(), &cx),
        &theme,
        AREA,
        &MonoMeasure::CELLS,
    );
    let texts = frame.list.texts();
    assert!(
        texts.contains(&"Open") && texts.contains(&"Close"),
        "{texts:?}"
    );
}
