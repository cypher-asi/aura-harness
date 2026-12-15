//! The chat bar's end over an agent, its info and PLAN box: laid out the
//! same whether held back, fading in or shown, so nothing on it moves
//! once it shows; left out and not pressable while held back, and faded
//! through the zui opacity layer while it comes in.

use super::*;
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::{BarEnd, TitleStyle};

/// [`four_panes`] with the chat's bar over a channel member with a plan,
/// its end showing as `end`.
fn member_bar(end: BarEnd) -> Model {
    let mut model = four_panes();
    let chat = &mut model.panes[1];
    chat.title = Some("WORKER".into());
    chat.title_style = TitleStyle::AgentHeader;
    chat.info = Some("WK7 · subagent".into());
    chat.closable = true;
    chat.expand = Some(false);
    chat.plan = true;
    chat.end = end;
    model
}

/// The quads painted inside the chat's bar, `model`'s end as it is.
fn bar_quads(model: Model) -> Vec<Quad> {
    let mut chrome = Chrome::default();
    chrome.update(model, None);
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    chrome.quads(&mut text, &mut out, 0.0);
    let bar = chrome.layout.bars[1].rect;
    let Layers { under, over, .. } = out;
    under
        .into_iter()
        .chain(over)
        .filter(|q| bar.contains(Point::new(q.x as f32, q.y as f32)))
        .collect()
}

/// Where quad `q` is, and how big.
fn place(q: &Quad) -> (i32, i32, u32, u32) {
    (q.x, q.y, q.w, q.h)
}

#[test]
fn the_end_is_laid_out_alike_however_it_shows() {
    let shown = Layout::of(&member_bar(BarEnd::Shown));
    let bar = &shown.bars[1];
    let plan = bar.plan.expect("the PLAN box");
    let info = bar.info.as_ref().expect("the info").end;
    for end in [BarEnd::Hidden, BarEnd::Fading(0.5)] {
        let layout = Layout::of(&member_bar(end));
        let other = &layout.bars[1];
        assert_eq!(other.plan, Some(plan), "{end:?}");
        assert_eq!(other.info.as_ref().map(|info| info.end), Some(info));
        assert_eq!(other.tabs, bar.tabs, "{end:?}");
        assert_eq!(other.title, bar.title, "{end:?}");
    }
}

#[test]
fn a_plan_box_held_back_is_not_pressed() {
    let middle = |layout: &Layout| {
        let plan = layout.bars[1].plan.expect("the PLAN box");
        Point::new(plan.center_x(), plan.center_y())
    };
    let hidden = Layout::of(&member_bar(BarEnd::Hidden));
    assert_ne!(
        hidden.hit(middle(&hidden)),
        Some(Hit::Plan(Pane::Chat)),
        "held back"
    );
    for end in [BarEnd::Fading(0.5), BarEnd::Shown] {
        let layout = Layout::of(&member_bar(end));
        assert_eq!(layout.hit(middle(&layout)), Some(Hit::Plan(Pane::Chat)));
    }
}

#[test]
fn a_held_back_end_paints_nothing_and_a_fading_one_paints_it_in_place_fainter() {
    let plan = Layout::of(&member_bar(BarEnd::Shown)).bars[1]
        .plan
        .expect("the PLAN box");
    let shown = bar_quads(member_bar(BarEnd::Shown));
    let hidden = bar_quads(member_bar(BarEnd::Hidden));
    let fading = bar_quads(member_bar(BarEnd::Fading(0.5)));

    let in_plan = |q: &&Quad| plan.contains(Point::new(q.x as f32, q.y as f32));
    assert!(shown.iter().any(|q| in_plan(&q)), "the PLAN box is drawn");
    assert_eq!(hidden.iter().filter(in_plan).count(), 0, "and held back");
    let end = shown.len() - hidden.len();
    assert!(end > "WK7 · subagent".len(), "the info's glyphs and PLAN's");

    let places = |quads: &[Quad]| quads.iter().map(place).collect::<Vec<_>>();
    assert_eq!(places(&fading), places(&shown), "in the same places");
    let faded: Vec<(&Quad, &Quad)> = shown
        .iter()
        .zip(&fading)
        .filter(|(s, f)| s.color != f.color)
        .collect();
    assert_eq!(faded.len(), end, "only the end fades");
    for (s, f) in faded {
        assert_eq!(s.color[..3], f.color[..3], "the same colour");
        let half = f32::from(s.color[3]) / 2.0;
        assert!(
            (f32::from(f.color[3]) - half).abs() <= 1.0,
            "half as opaque: {s:?} {f:?}"
        );
    }
}
