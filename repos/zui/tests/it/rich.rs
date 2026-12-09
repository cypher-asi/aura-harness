//! Rich text and bordered sides: a line of runs keeps each run's own
//! look and is as wide as its runs; a border runs along the sides its
//! rule names, all four unless one says.

use zui::component::{Marks, Run};
use zui::geom::{Color, Rect};
use zui::layout::MonoMeasure;
use zui::paint::Item;
use zui::style::token::COLOR_TEXT;
use zui::style::{Declarations, Selector, Sides, StyleSheet, TokenValue, Tokens};
use zui::{render, Key, Node, Theme};

const INK: Color = Color::rgb(1, 2, 3);
const RED: Color = Color::rgb(200, 0, 0);

fn theme() -> Theme {
    let tokens = Tokens::new().with(COLOR_TEXT, TokenValue::Color(INK));
    let sheet = StyleSheet::new()
        .rule(
            Selector::class("line"),
            Declarations::new().text(COLOR_TEXT),
        )
        .rule(
            Selector::class("framed"),
            Declarations::new().border(1.0, COLOR_TEXT),
        )
        .rule(
            Selector::class("open"),
            Declarations::new()
                .border(1.0, COLOR_TEXT)
                .border_sides(Sides::ALL.open_top()),
        );
    Theme::new("t", tokens, sheet)
}

#[test]
fn a_line_of_runs_is_as_wide_as_its_runs_and_keeps_their_looks() {
    let bold = Marks {
        bold: true,
        ..Marks::NONE
    };
    let runs = vec![
        Run::plain("ab"),
        Run::colored("cde", RED).on(INK).marked(bold),
    ];
    let root = Node::row().child(Node::rich(runs.clone()).class("line").key("line"));
    let frame = render(
        &root,
        &theme(),
        Rect::new(0.0, 0.0, 20.0, 1.0),
        &MonoMeasure::CELLS,
    );
    assert_eq!(frame.bounds(&Key::from("line")).w, 5.0);
    let item = frame.list.items.iter().find_map(|item| match item {
        Item::Runs {
            runs: painted,
            color,
            ..
        } => Some((painted.clone(), *color)),
        _ => None,
    });
    assert_eq!(
        item,
        Some((runs, INK)),
        "a run without a colour takes the node's"
    );
    assert_eq!(frame.list.texts(), ["ab", "cde"]);
}

#[test]
fn a_border_runs_along_every_side_unless_a_rule_names_some() {
    let sides = |class| {
        let root = Node::stack().child(Node::column().class(class));
        let frame = render(
            &root,
            &theme(),
            Rect::new(0.0, 0.0, 4.0, 4.0),
            &MonoMeasure::CELLS,
        );
        frame.list.items.iter().find_map(|item| match item {
            Item::Rect {
                border: Some(border),
                ..
            } => Some(border.sides),
            _ => None,
        })
    };
    assert_eq!(sides("framed"), Some(Sides::ALL));
    assert_eq!(
        sides("open"),
        Some(Sides {
            top: false,
            ..Sides::ALL
        })
    );
}
