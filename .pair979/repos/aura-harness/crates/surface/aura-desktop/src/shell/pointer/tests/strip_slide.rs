//! The ATTACHED strip sliding up out of the input box's rule as the first
//! image is attached, and back down behind it as the last one goes, a
//! frame of the display at a time on the design system's fold motion:
//! in an agent's chat, a channel's and a member's.

// Pixel positions are small enough for an f32, and whole in an i32.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use super::fold_motion::{channel, channel_stage};
use super::support::{cell_point, click_under, record_over_the_chat};
use super::*;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::design::FOLD;
use aura_ui_terminal::SidePanelTab;
use ratatui::layout::Rect;

/// A PNG to attach.
fn png() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 10, 200, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// Attach an image to the input, as a paste or a drop does, without a
/// frame after it.
fn attach(stage: &mut Stage) {
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.attach_image(&png()).unwrap();
}

/// Take every attachment off the input, as its remove buttons do,
/// without a frame after it.
fn remove_all(stage: &mut Stage) {
    let tui = &mut stage.shell.tabs.front_mut().tui;
    for label in 1..10 {
        tui.remove_attachment(AttachmentKind::Image, label);
    }
    assert_eq!(tui.attached_count(), 0);
}

/// The strip's box as last drawn.
fn strip(stage: &Stage) -> Rect {
    let tui = &stage.shell.tabs.front().tui;
    tui.attached_strip().expect("the strip is drawn")
}

/// The window's y of the top of grid row `row` in the strip's columns.
fn row_top(stage: &Stage, strip: Rect, row: u16) -> i32 {
    let middle = cell_point(stage, strip.x + 1, row).y;
    (middle - stage.shell.metrics.cell.height / 2.0).round() as i32
}

/// The pixel rows of the lines across the strip's columns painted from
/// the top of grid row `from` to the top of row `to`, top to bottom.
fn lines(stage: &Stage, strip: Rect, (from, to): (u16, u16)) -> Vec<i32> {
    let (from, to) = (row_top(stage, strip, from), row_top(stage, strip, to));
    let left = cell_point(stage, strip.x, 0).x;
    let right = cell_point(stage, strip.right() - 1, 0).x;
    let mut across: Vec<(i32, f32)> = Vec::new();
    let quads = &stage.shell.painter.scene().quads;
    let thin = quads.iter().filter(|quad| quad.h <= 3 && quad.w > quad.h);
    for quad in thin {
        let x = quad.x as f32 + quad.w as f32 / 2.0;
        if !(left..right).contains(&x) || !(from..to).contains(&quad.y) {
            continue;
        }
        match across.iter_mut().find(|(at, _)| *at == quad.y) {
            Some((_, width)) => *width += quad.w as f32,
            None => across.push((quad.y, quad.w as f32)),
        }
    }
    let mut ys: Vec<i32> = (across.into_iter())
        .filter(|&(_, width)| width >= (right - left) / 2.0)
        .map(|(y, _)| y)
        .collect();
    ys.sort_unstable();
    ys
}

/// The strip's top border as painted: the topmost line across its
/// columns above the input box's rule; `None` while it is behind it.
fn top_border(stage: &Stage, strip: Rect) -> Option<i32> {
    let rule = strip.bottom() - 1;
    lines(stage, strip, (strip.y, rule)).first().copied()
}

/// The input box's rule, the strip's bottom border, as painted.
fn rule_line(stage: &Stage, strip: Rect) -> i32 {
    let rule = strip.bottom() - 1;
    let found = lines(stage, strip, (rule, rule + 1));
    *found.first().expect("the rule is painted")
}

/// Draw `stage` until nothing moves.
fn settle(stage: &mut Stage) {
    stage.draw();
    stage.now += FOLD * 2;
    stage.draw();
}

/// Whether the last frame is the plain one: a frame painted again at the
/// same time, by the same painter so the thumbnails it decoded are the
/// same, paints the same quads.
fn at_rest(stage: &mut Stage) -> bool {
    let painted = stage.shell.painter.scene().quads.clone();
    stage.shell.dirty = true;
    stage.draw();
    stage.shell.painter.scene().quads == painted
}

/// The strip in place and at rest, its top border's pixel row and the
/// rule's: attached and drawn until it stops.
fn rested(stage: &mut Stage) -> (Rect, i32, i32) {
    attach(stage);
    settle(stage);
    // Its thumbnail decoded and painted, so the rest found is the
    // strip's as it shows the image.
    stage.land_thumbnails();
    let strip = strip(stage);
    let top = top_border(stage, strip).expect("the strip in place");
    (strip, top, rule_line(stage, strip))
}

/// Attach an image and check the strip rises from behind the rule,
/// easing out over [`FOLD`], then rests as the plain frame; remove it and
/// check it sinks back the same way.
fn opens_and_closes(stage: &mut Stage) {
    settle(stage);
    assert_eq!(stage.shell.tabs.front().tui.attached_strip(), None);
    let (strip, rest, rule) = rested(stage);
    remove_all(stage);
    settle(stage);

    attach(stage);
    stage.draw();
    assert_eq!(
        top_border(stage, strip),
        None,
        "the attach's frame: behind the rule"
    );
    assert!(stage.shell.dirty(), "frames follow");
    stage.now += FOLD / 3;
    stage.draw();
    let y = top_border(stage, strip).expect("on its way up");
    assert!(rest < y && y < rule, "{rest} < {y} < {rule}");
    let risen = (rule - y) as f32 / (rule - rest) as f32;
    assert!(risen > 0.5, "eased out: {risen} a third of the way in");
    assert_eq!(rule_line(stage, strip), rule, "the rule stays");
    stage.now += FOLD;
    stage.draw();
    // An image attached again is a preview of its own, whose thumbnail is
    // decoded anew off the window's thread: it lands on this frame, not
    // between the two `at_rest` compares, however busy the machine is.
    stage.land_thumbnails();
    assert_eq!(top_border(stage, strip), Some(rest), "in place");
    assert!(!stage.shell.strip_slides.sliding(stage.now), "at rest");
    assert!(at_rest(stage), "the plain frame");

    remove_all(stage);
    stage.draw();
    assert_eq!(top_border(stage, strip), Some(rest), "the removal's frame");
    assert!(stage.shell.dirty(), "frames follow");
    stage.now += FOLD / 3;
    stage.draw();
    let y = top_border(stage, strip).expect("on its way down");
    assert!(rest < y && y < rule, "{rest} < {y} < {rule}");
    let sunk = (y - rest) as f32 / (rule - rest) as f32;
    assert!(sunk > 0.5, "eased out: {sunk} a third of the way in");
    stage.now += FOLD;
    stage.draw();
    assert_eq!(top_border(stage, strip), None, "behind the rule");
    assert!(!stage.shell.strip_slides.sliding(stage.now), "at rest");
    assert!(!stage.shell.dirty(), "no more frames");
    assert!(at_rest(stage), "the plain frame");
}

#[test]
fn an_agents_strip_slides_up_and_back_down() {
    let mut stage = stage();
    stage.seed(false);
    opens_and_closes(&mut stage);
}

#[test]
fn a_channels_strip_slides_up_and_back_down() {
    let mut stage = channel_stage(SidePanelTab::ChannelInfo, channel(0));
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "m1");
    opens_and_closes(&mut stage);
}

#[test]
fn a_members_strip_slides_up_and_back_down() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(0));
    click_under(&mut stage, "Task of m2");
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.active_agent_id(), "m2", "{}", stage.shell.text());
    opens_and_closes(&mut stage);
}

#[test]
fn removing_the_image_part_way_turns_the_strip_round_where_it_is() {
    let mut stage = stage();
    stage.seed(false);
    let (strip, rest, rule) = rested(&mut stage);
    remove_all(&mut stage);
    settle(&mut stage);

    attach(&mut stage);
    stage.draw();
    stage.now += FOLD / 3;
    stage.draw();
    let rising = top_border(&stage, strip).expect("on its way up");

    remove_all(&mut stage);
    stage.draw();
    let turned = top_border(&stage, strip).expect("where it was");
    assert!(
        (turned - rising).abs() <= 1,
        "no jump: {rising} then {turned}"
    );
    stage.now += FOLD / 3;
    stage.draw();
    let sinking = top_border(&stage, strip).expect("on its way down");
    assert!(
        turned < sinking && sinking < rule,
        "{turned} < {sinking} < {rule}"
    );
    assert!(rest < turned);

    stage.now += FOLD;
    stage.draw();
    assert_eq!(top_border(&stage, strip), None, "behind the rule");
    assert!(!stage.shell.strip_slides.sliding(stage.now));
    assert!(at_rest(&mut stage));
}

#[test]
fn another_agent_part_way_ends_the_slide_at_once() {
    let mut stage = stage();
    stage.seed(false);
    settle(&mut stage);
    attach(&mut stage);
    stage.draw();
    stage.now += FOLD / 3;
    stage.draw();
    assert!(stage.shell.strip_slides.hidden(stage.now).is_some());

    stage.created("a2", "agent02");
    stage.draw();
    assert_eq!(stage.shell.strip_slides.hidden(stage.now), None);
    assert!(at_rest(&mut stage), "the new agent's plain frame");
}

#[test]
fn a_strip_a_view_over_the_chat_hid_comes_back_at_once() {
    let mut stage = record_over_the_chat();
    settle(&mut stage);
    attach(&mut stage);
    settle(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.detail_view().is_some(), "the record is over the chat");
    assert_eq!(tui.attached_strip(), None, "under it");

    let close = stage
        .shell
        .chrome
        .close_box(Pane::Chat)
        .expect("a close box");
    let close = Point::new(close.center_x(), close.center_y());
    stage.drag(close, close);
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.detail_view().is_none());
    assert!(tui.attached_strip().is_some(), "the strip shows again");
    assert_eq!(stage.shell.strip_slides.hidden(stage.now), None, "at once");
    let strip = strip(&stage);
    let shown = top_border(&stage, strip).expect("in place");
    settle(&mut stage);
    assert_eq!(top_border(&stage, strip), Some(shown), "where it rests");
}
