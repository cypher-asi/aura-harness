//! Placed nodes and text alignment: a node its logic placed goes where
//! it says, out of the flow; text sits across its box as its style says.

use zui::geom::{Color, Rect};
use zui::layout::MonoMeasure;
use zui::paint::Item;
use zui::style::token::{self, SPACE_S};
use zui::style::{Declarations, Selector, StyleSheet, TextAlign, TokenValue, Tokens};
use zui::{render, Frame, Key, Node, Theme};

const AREA: Rect = Rect::new(2.0, 3.0, 40.0, 10.0);

fn theme() -> Theme {
    let tokens = Tokens::new()
        .with(SPACE_S, TokenValue::Length(1.0))
        .with(token::COLOR_TEXT, TokenValue::Color(Color::rgb(1, 2, 3)));
    let sheet = StyleSheet::new()
        .rule(
            Selector::class("padded"),
            Declarations::new().padding(SPACE_S).gap(SPACE_S),
        )
        .rule(
            Selector::class("centred"),
            Declarations::new().text_align(TextAlign::Center),
        );
    Theme::new("t", tokens, sheet)
}

fn frame(root: &Node) -> Frame {
    render(root, &theme(), AREA, &MonoMeasure::CELLS)
}

fn at(frame: &Frame, key: &str) -> Rect {
    frame.bounds(&Key::from(key))
}

#[test]
fn a_placed_child_goes_where_it_is_placed_from_its_parents_corner() {
    let root = Node::row()
        .class("padded")
        .child(Node::text("abc").key("a"))
        .child(
            Node::stack()
                .key("placed")
                .place(Rect::new(10.0, 4.0, 5.0, 2.0)),
        )
        .child(Node::text("de").key("b"));
    let f = frame(&root);
    assert_eq!(at(&f, "placed"), Rect::new(12.0, 7.0, 5.0, 2.0));
    assert_eq!(at(&f, "a"), Rect::new(3.0, 4.0, 3.0, 8.0));
    assert_eq!(
        at(&f, "b"),
        Rect::new(7.0, 4.0, 2.0, 8.0),
        "the placed child takes no room nor gap in the flow"
    );
}

#[test]
fn a_placed_child_adds_nothing_to_its_parents_hug() {
    let hugging = Node::row()
        .child(
            Node::column()
                .key("box")
                .child(Node::text("ab"))
                .child(Node::text("long text").place(Rect::new(0.0, 0.0, 30.0, 1.0))),
        )
        .child(Node::spacer());
    let f = frame(&hugging);
    assert_eq!(at(&f, "box").w, 2.0);
}

#[test]
fn a_placed_childs_children_lay_out_inside_it() {
    let root = Node::stack().child(
        Node::row()
            .key("bar")
            .place(Rect::new(5.0, 0.0, 10.0, 2.0))
            .child(Node::text("x").key("x"))
            .child(Node::spacer())
            .child(Node::text("y").key("y")),
    );
    let f = frame(&root);
    assert_eq!(at(&f, "x"), Rect::new(7.0, 3.0, 1.0, 2.0));
    assert_eq!(at(&f, "y"), Rect::new(16.0, 3.0, 1.0, 2.0));
}

fn aligns(frame: &Frame) -> Vec<TextAlign> {
    frame
        .list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { align, .. } => Some(*align),
            _ => None,
        })
        .collect()
}

#[test]
fn text_alignment_is_inherited_and_reaches_the_display_list() {
    let root = Node::column()
        .child(Node::text("start"))
        .child(Node::column().class("centred").child(Node::text("mid")));
    assert_eq!(aligns(&frame(&root)), [TextAlign::Start, TextAlign::Center]);
}

#[test]
fn a_tint_colours_a_nodes_text_and_its_childrens() {
    let data = Color::rgb(220, 120, 40);
    let root = Node::column()
        .child(Node::text("themed"))
        .child(Node::column().tint(data).child(Node::text("tinted")));
    let colors: Vec<Color> = frame(&root)
        .list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(colors.len(), 2);
    assert_ne!(colors[0], data, "the theme's colour");
    assert_eq!(colors[1], data, "the data's, through its parent");
}
