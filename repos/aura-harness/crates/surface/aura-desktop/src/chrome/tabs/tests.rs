use super::*;
use crate::chrome::{Chrome, Model};
use crate::geom::rgba;
use crate::grid::{Metrics, Palette};
use aura_ui_terminal::animation::{TabSwipe, TAB_SWIPE};
use aura_ui_terminal::{ChatTab, Pane};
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
    };
    let mut chrome = Chrome::default();
    chrome.update(
        Model {
            panes: vec![pane],
            covered: false,
            origin: Point::new(6.0, 6.0),
            metrics: Metrics::new(14.0),
            palette: Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber")),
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
    let mut swipe = TabSwipe::rest(0, t0);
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

    let end = accent_strokes(&chrome(1, Some(swipe.span(t0 + TAB_SWIPE))));
    assert!(end[0].is_empty() && !end[1].is_empty(), "the end");
}

#[test]
fn the_accent_moves_by_fractions_of_a_box_from_frame_to_frame() {
    let t0 = Instant::now();
    let mut swipe = TabSwipe::rest(0, t0);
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
    let mut swipe = TabSwipe::rest(0, t0);
    swipe.retarget(2, t0);
    let midway = t0 + ms(30);
    let before = accent_strokes(&chrome(2, Some(swipe.span(midway))));
    swipe.retarget(1, midway);
    let after = accent_strokes(&chrome(1, Some(swipe.span(midway))));
    assert_eq!(before, after, "no jump on the second click");
    let end = accent_strokes(&chrome(1, Some(swipe.span(midway + TAB_SWIPE))));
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
    assert_eq!(ink(1), pen.palette.text, "the label leads the border");
    assert_eq!(ink(0), pen.palette.muted);
}
