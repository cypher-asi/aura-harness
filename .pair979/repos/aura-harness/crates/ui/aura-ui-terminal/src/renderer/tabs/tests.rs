use super::view::place_accent;
use super::*;
use crate::animation::{TabsAccent, ACCENT_SWIPE};
use crate::renderer::chrome::Scene;
use crate::{TabStyle, Theme};
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use std::time::{Duration, Instant};
use zui::style::token::COLOR_ACCENT;

const LABELS: [&str; 3] = ["CHAT", "TERMINAL", "PLANNER"];
const ACCENT: Color = Color::Cyan;

fn tabs(active: usize) -> Tabs<usize> {
    let layout = TabLayout::new([0, 1, 2], |i| LABELS[i], |i| LABELS[i], 40);
    Tabs::new(layout, Some(active), None)
}

/// The bar's three rows with `tabs`' labels and the accent at `accent`.
fn draw(tabs: &Tabs<usize>, accent: AccentSpan, height: u16) -> Buffer {
    draw_styled(tabs, accent, (height, TabStyle::Full))
}

/// [`draw`] with the tabs drawn in `style`.
fn draw_styled(tabs: &Tabs<usize>, accent: AccentSpan, (height, style): (u16, TabStyle)) -> Buffer {
    let bar = Rect::new(0, 0, 40, height);
    let mut buf = Buffer::empty(bar);
    let theme = Theme::cyber().with_tab_style(style);
    draw_tabs(&mut buf, bar, 39, tabs, &theme);
    let mut scene = Scene::new(bar, &theme).with_color(COLOR_ACCENT, ACCENT);
    place_accent(&mut scene, (bar, 39), (tabs, accent), style);
    scene.draw(&mut buf);
    buf
}

/// The columns of row `y` in the accent.
fn lit(buf: &Buffer, y: u16) -> Vec<u16> {
    (0..buf.area.width)
        .filter(|&x| buf[(x, y)].fg == ACCENT)
        .collect()
}

/// Tab `index`'s columns, its left divider to its right one.
fn slot(tabs: &Tabs<usize>, index: usize) -> (u16, u16) {
    let cell = tabs.layout.cells[index];
    (cell.start - 1, cell.start + cell.width)
}

fn span((left, right): (u16, u16)) -> Vec<u16> {
    (left..=right).collect()
}

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn at_rest_the_accent_outlines_the_shown_tab_from_divider_to_divider() {
    let tabs = tabs(1);
    let buf = draw(&tabs, tabs.resting_accent().expect("a tab shown"), 3);
    let (left, right) = slot(&tabs, 1);
    assert_eq!(lit(&buf, 0), span((left, right)), "the frame's top");
    assert_eq!(lit(&buf, 2), span((left, right)), "and bottom");
    assert_eq!(lit(&buf, 1), [left, right], "both dividers");
}

#[test]
fn a_swipe_drains_the_old_tab_toward_the_new_one_as_it_fills() {
    let tabs = tabs(1);
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(1, t0);
    let (old, new) = (slot(&tabs, 0), slot(&tabs, 1));

    let start = draw(&tabs, swipe.span(t0), 3);
    assert_eq!(lit(&start, 0), span(old), "the start: still on the old tab");

    let middle = draw(&tabs, swipe.span(t0 + ms(30)), 3);
    let top = lit(&middle, 0);
    let (first, last) = (top[0], top[top.len() - 1]);
    assert!(
        first > old.0,
        "drained from the old tab's far side: {top:?}"
    );
    assert!(
        last < new.1,
        "filling from the new tab's near side: {top:?}"
    );
    assert!(
        top.contains(&old.1),
        "no gap at the shared divider: {top:?}"
    );
    assert!(
        top.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "one run: {top:?}"
    );
    assert_eq!(lit(&middle, 2), top, "the bottom keeps up with the top");
    assert_eq!(lit(&middle, 1), [old.1], "only the divider it spans");

    let end = draw(&tabs, swipe.span(t0 + ACCENT_SWIPE), 3);
    assert_eq!(lit(&end, 0), span(new), "the end: on the new tab alone");
    assert_eq!(lit(&end, 1), [new.0, new.1]);
}

#[test]
fn every_frame_of_a_swipe_lights_about_one_tab_and_never_two() {
    let tabs = tabs(2);
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(2, t0);
    let longest = (0..3)
        .map(|i| slot(&tabs, i).1 - slot(&tabs, i).0 + 1)
        .max();
    for step in 0..=10 {
        let top = lit(&draw(&tabs, swipe.span(t0 + ms(step * 15)), 3), 0);
        let count = u16::try_from(top.len()).unwrap();
        // A slot's columns, give or take a shared divider and rounding.
        assert!(count <= longest.unwrap() + 2, "step {step}: {top:?}");
        assert!(
            count + 2 >= slot(&tabs, 0).1 - slot(&tabs, 0).0,
            "step {step}"
        );
    }
}

#[test]
fn an_interrupted_swipe_goes_on_from_where_it_is_drawn() {
    let tabs = tabs(1);
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(2, t0);
    let midway = t0 + ms(30);
    let before = lit(&draw(&tabs, swipe.span(midway), 3), 0);
    swipe.retarget(1, midway);
    let after = lit(&draw(&tabs, swipe.span(midway), 3), 0);
    assert_eq!(before, after, "the second click does not jump");
    let settled = lit(&draw(&tabs, swipe.span(midway + ACCENT_SWIPE), 3), 0);
    assert_eq!(settled, span(slot(&tabs, 1)));
}

#[test]
fn a_bar_of_one_row_lights_the_dividers_alone() {
    let tabs = tabs(0);
    let buf = draw(&tabs, AccentSpan::on(0), 1);
    let (left, right) = slot(&tabs, 0);
    assert_eq!(lit(&buf, 0), [left, right]);
}

#[test]
fn icon_tabs_take_the_accent_after_the_labelled_ones() {
    let mut tabs = tabs(0);
    tabs.layout = TabLayout::new([0, 1], |i| LABELS[i], |i| LABELS[i], 30);
    tabs.icon_tab = Some(IconTab {
        tab: 2,
        icon: "🖥 ",
        cell: Some(Rect::new(31, 1, 4, 1)),
    });
    tabs.active = Some(2);
    let accent = tabs.resting_accent().expect("the icon is shown");
    assert_eq!(accent, AccentSpan::on(2));
    let buf = draw(&tabs, accent, 3);
    assert_eq!(lit(&buf, 0), span((30, 35)));
}

#[test]
fn the_shown_tab_is_in_the_content_gray_and_one_under_the_pointer_is_shaded() {
    let colors = Theme::cyber().colors;
    assert_eq!(tab_style(true, true, &Theme::cyber()).fg, Some(colors.text));
    let hovered = tab_style(false, true, &Theme::cyber());
    assert_eq!(
        (hovered.bg, hovered.fg),
        (Some(colors.surface_hover), Some(colors.muted))
    );
    assert_eq!(tab_style(false, false, &Theme::cyber()).bg, None);
}

#[test]
fn the_bottom_style_underlines_the_shown_tab_alone() {
    let tabs = tabs(1);
    let buf = draw_styled(&tabs, AccentSpan::on(1), (3, TabStyle::Bottom));
    assert!(lit(&buf, 0).is_empty(), "no top line");
    assert!(lit(&buf, 1).is_empty(), "no dividers");
    assert_eq!(lit(&buf, 2), span(slot(&tabs, 1)), "the line under it");
    for x in lit(&buf, 2) {
        assert_eq!(buf[(x, 2)].symbol(), "─", "drawn where the row was blank");
    }
    let label = slot(&tabs, 1).0 + 2;
    assert_eq!(buf[(label, 1)].fg, Theme::cyber().colors.text);
}

#[test]
fn the_none_style_lights_the_shown_label_and_no_lines() {
    let tabs = tabs(1);
    let colors = Theme::cyber().colors;
    let buf = draw_styled(&tabs, AccentSpan::on(1), (3, TabStyle::Borderless));
    for y in 0..3 {
        assert!(lit(&buf, y).is_empty(), "row {y}");
        assert!(
            (0..40).all(|x| buf[(x, y)].symbol() != "─"),
            "no line on row {y}"
        );
    }
    let (left, right) = slot(&tabs, 1);
    let shown: Vec<Color> = (left + 1..right)
        .filter(|&x| buf[(x, 1)].symbol() != " ")
        .map(|x| buf[(x, 1)].fg)
        .collect();
    assert!(!shown.is_empty());
    assert!(shown.iter().all(|&fg| fg == colors.success), "{shown:?}");
    let other = slot(&tabs, 0).0 + 2;
    assert_eq!(buf[(other, 1)].fg, colors.muted);
}
