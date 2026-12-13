//! Compare what reaches the painter, not just the shell's frame counter.
use super::*;
use crate::chat::hits::ChatHit;
use crate::scene::{GlyphKind, Motion, Quad};
use aura_ui::events::{MessageData, MessageRole};
use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};

fn spinner(stage: &mut Stage) -> Quad {
    let scene = stage.shell.frame(stage.now);
    *scene
        .quads
        .iter()
        .filter(|q| {
            matches!(
                q.motion,
                Motion::Glyph {
                    kind: GlyphKind::Spinner(_),
                    ..
                }
            )
        })
        .min_by_key(|q| q.x)
        .expect("left spinner")
}

fn sample(scroll: bool, pace: AnimationPace) -> usize {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.stats.load = Load::fixed(pace);
    stage.shell.commands((0..80).map(|i| {
        UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            format!("message {i}"),
        ))
    }));
    stage.shell.frame(stage.now);
    let mut last = spinner(&mut stage);
    let chat = stage.shell.painter.chat();
    let over = chat
        .find(|hit| matches!(hit, ChatHit::Text { .. }))
        .expect("chat text");
    stage.shell.pointer_moved(over);
    let mut changes = 0;
    for i in 0..120 {
        stage.pass(Duration::from_nanos(16_666_667));
        if scroll {
            let y = if i < 60 { 6.0 } else { -6.0 };
            stage.shell.wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y)),
                stage.now,
            );
        }
        if i == 59 {
            assert_eq!(
                stage.shell.tabs.front().tui.chat_view().unwrap().following,
                !scroll
            );
        }
        if stage.shell.dirty() {
            let next = spinner(&mut stage);
            assert_eq!(next.motion, last.motion);
            changes += usize::from((next.u, next.v) != (last.u, last.v));
            last = next;
        }
    }
    changes
}

#[test]
fn sustained_chat_scroll_keeps_the_sidebar_spinner_in_place_and_on_time() {
    let counts = [
        sample(false, AnimationPace::Twice),
        sample(true, AnimationPace::Twice),
        sample(true, AnimationPace::EveryOther),
    ];
    assert_eq!(counts, [120; 3]);
}
