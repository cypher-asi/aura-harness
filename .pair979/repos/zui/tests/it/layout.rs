//! Layout, painting, hit regions and frames.

use zui::component::{CrossAlign, Cursor, Justify, Sizing};
use zui::geom::{Color, Point, Rect};
use zui::layout::MonoMeasure;
use zui::paint::Item;
use zui::style::token::{self, SPACE_S};
use zui::style::{Declarations, Selector, StyleSheet, TokenValue, Tokens};
use zui::{render, Frame, Key, Node, Theme};

const AREA: Rect = Rect::new(0.0, 0.0, 40.0, 10.0);

fn theme() -> Theme {
    let tokens = Tokens::new()
        .with(SPACE_S, TokenValue::Length(1.0))
        .with(token::COLOR_SURFACE, TokenValue::Color(Color::rgb(9, 9, 9)));
    let sheet = StyleSheet::new()
        .rule(
            Selector::class("padded"),
            Declarations::new().padding(SPACE_S).gap(SPACE_S),
        )
        .rule(
            Selector::class("filled"),
            Declarations::new().fill(token::COLOR_SURFACE),
        )
        .rule(
            Selector::class("fixed"),
            Declarations::new().width(5.0).height(2.0),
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
fn a_row_hugs_its_children_and_spaces_them_by_gap_and_padding() {
    let root = Node::row()
        .class("padded")
        .child(Node::text("abc").key("a"))
        .child(Node::text("de").key("b"));
    let f = frame(&root);
    assert_eq!(
        at(&f, "a"),
        Rect::new(1.0, 1.0, 3.0, 8.0),
        "stretched down by default"
    );
    assert_eq!(at(&f, "b"), Rect::new(5.0, 1.0, 2.0, 8.0));
}

#[test]
fn fill_children_share_what_is_left_by_weight() {
    let root = Node::row()
        .child(Node::text("ab").key("hug"))
        .child(Node::column().key("one").width(Sizing::Fill(1)))
        .child(Node::column().key("three").width(Sizing::Fill(3)));
    let f = frame(&root);
    assert_eq!(at(&f, "one").w, 9.5);
    assert_eq!(at(&f, "three"), Rect::new(11.5, 0.0, 28.5, 10.0));
}

#[test]
fn justify_and_align_place_hugging_children() {
    let root = Node::row()
        .justify(Justify::End)
        .align(CrossAlign::Center)
        .child(Node::text("ab").key("a"));
    assert_eq!(at(&frame(&root), "a"), Rect::new(38.0, 4.5, 2.0, 1.0));
    let root = Node::row()
        .justify(Justify::SpaceBetween)
        .align(CrossAlign::Start)
        .child(Node::text("a").key("a"))
        .child(Node::text("b").key("b"));
    let f = frame(&root);
    assert_eq!(at(&f, "a").x, 0.0);
    assert_eq!(at(&f, "b"), Rect::new(39.0, 0.0, 1.0, 1.0));
}

#[test]
fn style_sizes_win_over_content_and_shares_are_fractions() {
    let root = Node::column()
        .align(CrossAlign::Start)
        .child(Node::text("long text").key("fixed").class("fixed"))
        .child(
            Node::row()
                .key("bar")
                .width(Sizing::Share(0.25))
                .height(Sizing::Share(0.5)),
        );
    let f = frame(&root);
    assert_eq!(at(&f, "fixed"), Rect::new(0.0, 0.0, 5.0, 2.0));
    assert_eq!(at(&f, "bar"), Rect::new(0.0, 2.0, 10.0, 5.0));
}

#[test]
fn a_stack_lays_children_over_each_other() {
    let root = Node::stack()
        .justify(Justify::Center)
        .align(CrossAlign::End)
        .child(Node::column().key("back").fill_width().fill_height())
        .child(Node::text("hi").key("front"));
    let f = frame(&root);
    assert_eq!(at(&f, "back"), AREA);
    assert_eq!(at(&f, "front"), Rect::new(19.0, 9.0, 2.0, 1.0));
}

#[test]
fn reveal_scales_a_nodes_height_and_cuts_its_children() {
    let fold = Node::column()
        .key("fold")
        .reveal(0.5)
        .children((0..4).map(|i| Node::text("x").key(format!("r{i}"))));
    let root = Node::column()
        .align(CrossAlign::Start)
        .child(fold)
        .child(Node::text("after").key("after"));
    let f = frame(&root);
    assert_eq!(at(&f, "fold").h, 2.0);
    assert_eq!(at(&f, "r3").y, 3.0, "laid out at full height");
    assert_eq!(at(&f, "after").y, 2.0, "what follows moves up");
    assert!(f
        .list
        .items
        .contains(&Item::PushClip(Rect::new(0.0, 0.0, 1.0, 2.0))));
}

#[test]
fn painting_emits_boxes_text_and_layers_in_order() {
    let root = Node::column()
        .class("filled")
        .opacity(0.5)
        .offset(Point::new(2.0, 0.0))
        .child(Node::text("hi"));
    let f = frame(&root);
    assert!(
        matches!(f.list.items[0], Item::PushLayer(layer) if (layer.opacity - 0.5).abs() < 1e-6)
    );
    assert!(
        matches!(f.list.items[1], Item::Rect { fill: Some(c), .. } if c == Color::rgb(9, 9, 9))
    );
    assert_eq!(f.list.texts(), ["hi"]);
    assert_eq!(f.list.items.last(), Some(&Item::PopLayer));
}

#[test]
fn the_topmost_hit_region_wins_and_regions_move_and_cut_with_their_parents() {
    let root = Node::stack()
        .child(
            Node::column()
                .key("under")
                .hit(Cursor::Default)
                .fill_width()
                .fill_height(),
        )
        .child(
            Node::column()
                .clip()
                .width(Sizing::Share(0.5))
                .offset(Point::new(5.0, 0.0))
                .child(
                    Node::text("a very long label here")
                        .key("over")
                        .hit(Cursor::Pointer),
                ),
        );
    let f = frame(&root);
    assert_eq!(f.hit(Point::new(6.0, 0.5)), Some(&Key::from("over")));
    assert_eq!(
        f.list.hit(Point::new(6.0, 0.5)).map(|(_, c)| c),
        Some(Cursor::Pointer)
    );
    assert_eq!(
        f.hit(Point::new(1.0, 0.5)),
        Some(&Key::from("under")),
        "moved right by its layer"
    );
    assert_eq!(
        f.hit(Point::new(30.0, 0.5)),
        Some(&Key::from("under")),
        "cut to its parent"
    );
    assert!(!f.has(&Key::from("missing")));
    assert_eq!(f.bounds(&Key::from("missing")), Rect::default());
}

#[test]
fn caps_set_text_in_capitals() {
    let sheet = StyleSheet::new().rule(
        Selector::class("heading"),
        Declarations::new().type_style(zui::style::TextStyle {
            caps: true,
            ..Default::default()
        }),
    );
    let theme = Theme::new("t", Tokens::new(), sheet);
    let f = render(
        &Node::text("files").class("heading"),
        &theme,
        AREA,
        &MonoMeasure::CELLS,
    );
    assert_eq!(f.list.texts(), ["FILES"]);
}

#[test]
fn a_minimum_width_widens_a_hugging_box_while_its_parent_has_the_room() {
    let sheet =
        StyleSheet::new().rule(Selector::class("card"), Declarations::new().min_width(12.0));
    let theme = Theme::new("t", Tokens::new(), sheet);
    let card = |text: &str| {
        Node::column()
            .key("card")
            .class("card")
            .child(Node::text(text))
    };
    let wide = Node::stack().child(card("abc"));
    let f = render(&wide, &theme, AREA, &MonoMeasure::CELLS);
    assert_eq!(at(&f, "card").w, 12.0, "the minimum, past its words");

    let narrow = Rect::new(0.0, 0.0, 8.0, 10.0);
    let f = render(&wide, &theme, narrow, &MonoMeasure::CELLS);
    assert_eq!(at(&f, "card").w, 8.0, "no wider than the room");

    let long = Node::stack().child(card("abcdefghijkl"));
    let f = render(
        &long,
        &theme,
        Rect::new(0.0, 0.0, 6.0, 10.0),
        &MonoMeasure::CELLS,
    );
    assert_eq!(at(&f, "card").w, 12.0, "its words, which no room cuts");

    let row = Node::row().child(card("ab"));
    let f = render(&row, &theme, narrow, &MonoMeasure::CELLS);
    assert_eq!(at(&f, "card").w, 8.0, "along a row too");
}
