use super::*;
use crate::chrome::{Chrome, Model};
use crate::geom::rgba;
use crate::grid::{Metrics, Palette};
use crate::scene::Quad;
use aura_ui_terminal::animation::{TabsAccent, ACCENT_SWIPE};
use aura_ui_terminal::{ChatTab, Pane, TabStyle};
use ratatui::layout::Rect;
use ratatui::style::Color as TermColor;
use std::time::{Duration, Instant};

const TABS: [PaneTab; 3] = [
    PaneTab::Chat(ChatTab::Chat),
    PaneTab::Chat(ChatTab::Terminal),
    PaneTab::Chat(ChatTab::Graph),
];

/// The chat bar with `TABS`, `active` shown and the accent at `accent`.
fn chrome(active: usize, accent: Option<AccentSpan>) -> Chrome {
    styled(active, accent, TabStyle::Full)
}

/// [`chrome`] with its tabs drawn in `style`.
fn styled(active: usize, accent: Option<AccentSpan>, style: TabStyle) -> Chrome {
    let area = Rect::new(0, 0, 80, 30);
    let pane = PaneChrome {
        pane: Pane::Chat,
        area,
        bar: Rect::new(0, 0, 80, 2),
        tabs: TABS.to_vec(),
        icon_tab: None,
        lead_icon_tabs: Vec::new(),
        active: Some(TABS[active]),
        accent,
        title: None,
        info: None,
        info_short: None,
        info_color: TermColor::Reset,
        closable: false,
        expand: None,
        scope: None,
        title_style: aura_ui_terminal::TitleStyle::Boxed,
        plan: false,
        end: aura_ui_terminal::BarEnd::Shown,
    };
    let mut chrome = Chrome::default();
    chrome.update(
        Model {
            panes: vec![pane],
            covered: false,
            origin: Point::new(6.0, 6.0),
            metrics: Metrics::new(14.0),
            palette: Palette::from_theme(
                &aura_ui_terminal::Theme::by_name("cyber").with_tab_style(style),
            ),
        },
        None,
    );
    chrome
}

fn strip(chrome: &Chrome) -> &TabStrip {
    &chrome.layout.bars[0].tabs
}

/// A stroke in the accent: its left and right edges, top and height,
/// in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stroke {
    left: f32,
    right: f32,
    top: f32,
    height: f32,
}

/// The accent's strokes over each tab's box, as drawn.
fn accent_strokes(chrome: &Chrome) -> Vec<Vec<Stroke>> {
    let pen = chrome.pen(0.0).expect("a model");
    let accent = rgba(pen.palette.accent);
    let strip = strip(chrome);
    strip
        .labels
        .iter()
        .map(|label| {
            let mut out = Vec::new();
            strip.tab_box(&mut out, label.rect, (label.tab, None), &pen);
            // Quads sit on whole pixels.
            #[allow(clippy::cast_precision_loss)]
            let px = |pixels: i32| pixels as f32;
            out.iter()
                .filter(|quad| quad.color == accent)
                .map(|quad| Stroke {
                    left: px(quad.x),
                    right: px(quad.x) + px(i32::try_from(quad.w).unwrap()),
                    top: px(quad.y),
                    height: px(i32::try_from(quad.h).unwrap()),
                })
                .collect()
        })
        .collect()
}

/// The top stroke over a box: the widest of its strokes along the top.
fn top_stroke(strokes: &[Stroke]) -> Option<Stroke> {
    let top = strokes.iter().map(|s| s.top).fold(f32::INFINITY, f32::min);
    strokes
        .iter()
        .filter(|s| (s.top - top).abs() < 0.01 && s.height < s.right - s.left)
        .copied()
        .max_by(|a, b| (a.right - a.left).total_cmp(&(b.right - b.left)))
}

/// Whether the box has a side lit: a stroke taller than wide at `x`.
fn side_lit(strokes: &[Stroke], x: f32) -> bool {
    strokes
        .iter()
        .any(|s| s.height > s.right - s.left && (s.left - x).abs() < 2.0)
}

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn at_rest_the_shown_tabs_box_is_outlined_in_the_accent_alone() {
    let chrome = chrome(1, None);
    let strokes = accent_strokes(&chrome);
    assert!(
        strokes[0].is_empty() && strokes[2].is_empty(),
        "{strokes:?}"
    );
    let rect = strip(&chrome).labels[1].rect;
    let top = top_stroke(&strokes[1]).expect("lit");
    assert_eq!((top.left, top.right), (rect.x, rect.x + rect.width));
    assert!(side_lit(&strokes[1], rect.x));
    assert!(side_lit(&strokes[1], rect.x + rect.width - 1.0));
}

#[test]
fn a_swipe_runs_from_the_old_box_to_the_new_one_to_the_pixel() {
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(1, t0);

    let start = accent_strokes(&chrome(1, Some(swipe.span(t0))));
    assert!(!start[0].is_empty() && start[1].is_empty(), "the start");

    let middle = chrome(1, Some(swipe.span(t0 + ms(30))));
    let strokes = accent_strokes(&middle);
    let (old, new) = (strip(&middle).labels[0].rect, strip(&middle).labels[1].rect);
    let drained = top_stroke(&strokes[0]).expect("the old box still lit");
    let filled = top_stroke(&strokes[1]).expect("the new box lit");
    assert!(
        drained.left > old.x,
        "drained from its far side: {drained:?}"
    );
    assert!((drained.right - (old.x + old.width)).abs() < 0.01);
    assert!(
        (filled.left - new.x).abs() < 0.01,
        "filled from its near side"
    );
    assert!(filled.right < new.x + new.width, "{filled:?}");
    assert!(!side_lit(&strokes[0], old.x), "the far side went dark");
    assert!(side_lit(&strokes[0], old.x + old.width - 1.0));
    assert!(side_lit(&strokes[1], new.x));
    assert!(!side_lit(&strokes[1], new.x + new.width - 1.0));
    assert!(strokes[2].is_empty());

    let end = accent_strokes(&chrome(1, Some(swipe.span(t0 + ACCENT_SWIPE))));
    assert!(end[0].is_empty() && !end[1].is_empty(), "the end");
}

#[test]
fn the_accent_moves_by_fractions_of_a_box_from_frame_to_frame() {
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(1, t0);
    let lefts: Vec<f32> = (1..=5)
        .map(|frame| {
            let chrome = chrome(1, Some(swipe.span(t0 + ms(frame * 8))));
            top_stroke(&accent_strokes(&chrome)[0]).map_or(f32::MAX, |s| s.left)
        })
        .collect();
    assert!(
        lefts.windows(2).all(|pair| pair[1] > pair[0]),
        "drains a little more each frame: {lefts:?}"
    );
}

#[test]
fn an_interrupted_swipe_goes_on_from_where_its_strokes_are() {
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(2, t0);
    let midway = t0 + ms(30);
    let before = accent_strokes(&chrome(2, Some(swipe.span(midway))));
    swipe.retarget(1, midway);
    let after = accent_strokes(&chrome(1, Some(swipe.span(midway))));
    assert_eq!(before, after, "no jump on the second click");
    let end = accent_strokes(&chrome(1, Some(swipe.span(midway + ACCENT_SWIPE))));
    assert!(end[0].is_empty() && !end[1].is_empty() && end[2].is_empty());
}

#[test]
fn the_shown_tabs_label_is_lit_at_once() {
    let chrome = chrome(1, Some(AccentSpan::on(0)));
    let pen = chrome.pen(0.0).expect("a model");
    let strip = strip(&chrome);
    let ink = |index: usize| {
        let label = &strip.labels[index];
        strip.tab_box(&mut Vec::new(), label.rect, (label.tab, None), &pen)
    };
    assert_eq!(ink(1), rgba(pen.palette.text), "the label leads the border");
    assert_eq!(ink(0), rgba(pen.palette.muted));
}

/// Every quad of each tab's box as drawn, with the ink of its label.
fn boxes(chrome: &Chrome) -> Vec<(Vec<Quad>, [u8; 4])> {
    let pen = chrome.pen(0.0).expect("a model");
    let strip = strip(chrome);
    strip
        .labels
        .iter()
        .map(|label| {
            let mut out = Vec::new();
            let ink = strip.tab_box(&mut out, label.rect, (label.tab, None), &pen);
            (out, ink)
        })
        .collect()
}

#[test]
fn the_bottom_style_draws_only_each_boxs_bottom_line() {
    let chrome = styled(1, Some(AccentSpan::on(1)), TabStyle::Bottom);
    let pen = chrome.pen(0.0).expect("a model");
    for ((quads, _), label) in boxes(&chrome).iter().zip(&strip(&chrome).labels) {
        let rect = label.rect;
        assert!(!quads.is_empty(), "a line under {:?}", label.tab);
        for quad in quads {
            #[allow(clippy::cast_precision_loss)]
            let (y, h) = (quad.y as f32, quad.h as f32);
            assert!(
                (y - (rect.y + rect.height - pen.line)).abs() < 0.01 && (h - pen.line).abs() < 0.01,
                "only the bottom stroke: {quad:?} in {rect:?}"
            );
        }
    }
    let strokes = accent_strokes(&chrome);
    assert!(strokes[0].is_empty() && strokes[2].is_empty());
    let rect = strip(&chrome).labels[1].rect;
    assert_eq!(strokes[1].len(), 1, "the shown tab's bottom alone");
    assert!((strokes[1][0].left - rect.x).abs() < 0.01);
    assert!((strokes[1][0].right - (rect.x + rect.width)).abs() < 0.01);
    let inks: Vec<[u8; 4]> = boxes(&chrome).iter().map(|(_, ink)| *ink).collect();
    assert_eq!(
        inks[1],
        rgba(pen.palette.text),
        "the label as in the full style"
    );
    assert_eq!(inks[0], rgba(pen.palette.muted));
}

#[test]
fn the_bottom_style_swipes_along_the_bottom_line() {
    let t0 = Instant::now();
    let mut swipe = TabsAccent::rest(0);
    swipe.retarget(1, t0);
    let chrome = styled(1, Some(swipe.span(t0 + ms(30))), TabStyle::Bottom);
    let strokes = accent_strokes(&chrome);
    let new = strip(&chrome).labels[1].rect;
    assert_eq!(strokes[0].len(), 1, "the old box drains");
    assert_eq!(strokes[1].len(), 1, "the new box fills");
    assert!((strokes[1][0].left - new.x).abs() < 0.01);
    assert!(strokes[1][0].right < new.x + new.width);
}

#[test]
fn the_none_style_draws_no_lines_and_lights_the_shown_label() {
    let chrome = styled(1, Some(AccentSpan::on(1)), TabStyle::Borderless);
    let pen = chrome.pen(0.0).expect("a model");
    let drawn = boxes(&chrome);
    assert!(drawn.iter().all(|(quads, _)| quads.is_empty()), "{drawn:?}");
    assert_eq!(
        drawn[1].1,
        rgba(pen.palette.accent),
        "the shown label in the accent"
    );
    assert_eq!(drawn[0].1, rgba(pen.palette.muted));
    assert_eq!(drawn[2].1, rgba(pen.palette.muted));

    // The pointer still shades a tab.
    let strip = strip(&chrome);
    let label = &strip.labels[0];
    let mut out = Vec::new();
    strip.tab_box(&mut out, label.rect, (label.tab, Some(label.tab)), &pen);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].color, rgba(pen.palette.hover));
}

#[test]
fn the_full_style_outlines_every_box() {
    let drawn = boxes(&chrome(1, Some(AccentSpan::on(1))));
    assert!(drawn.iter().all(|(quads, _)| quads.len() >= 4), "{drawn:?}");
}
