//! Clicking SWARM: a slot, else its object, opens that item over the
//! chat; Esc brings SWARM back.

use super::super::model::tests::task;
use super::super::tests::{channel_app, draw};
use super::*;
use crate::app::ChatTab;
use crate::events::{TaskState, UiCommand};
use crossterm::event::{KeyCode, KeyEvent};

fn swarm_app() -> App {
    let mut app = channel_app();
    app.process_command(UiCommand::SetTasks(vec![task(
        "t1",
        "a0",
        TaskState::Running,
    )]));
    app.set_host_canvas(true);
    app.show_chat_tab(ChatTab::Swarm);
    draw(&mut app, &crate::Theme::cyber());
    app
}

/// The middle of a cell of `rect`'s first row, `dx` in from its left.
fn on(rect: crate::canvas::CanvasRect, dx: u16, dy: u16) -> (f32, f32) {
    (f32::from(rect.x + dx) + 0.5, f32::from(rect.y + dy) + 0.5)
}

#[test]
fn a_slot_is_hit_before_its_object_and_empty_canvas_hits_nothing() {
    let app = swarm_app();
    let layout = app.swarm().layout();
    let slot = layout.slot(&SlotKey::Task("t1".into())).unwrap().rect;
    let (x, y) = on(slot, 2, 0);
    assert_eq!(layout.hit_at(x, y), Some(SwarmItem::Task("t1".into())));
    let agent = layout.rect_of(&ObjectKey::Agent("a0".into())).unwrap();
    let (x, y) = on(agent, 2, 1);
    assert_eq!(layout.hit_at(x, y), Some(SwarmItem::Agent("a0".into())));
    assert_eq!(layout.hit_at(0.5, 0.5), None);
    assert_eq!(layout.hit_at(-4.0, 2.0), None);
}

#[test]
fn each_kind_opens_its_view_and_esc_brings_swarm_back() {
    let mut app = swarm_app();
    let layout = app.swarm().layout().clone();
    let click = |app: &mut App, at: (f32, f32)| assert!(app.click_canvas_at(at.0, at.1));

    let q1 = layout.slot(&SlotKey::Entry("q1".into())).unwrap().rect;
    click(&mut app, on(q1, 2, 0));
    assert!(
        matches!(app.detail_view(), Some(DetailView::MergeEntry(panel)) if panel.entry_id == "q1")
    );
    app.close_detail();

    click(
        &mut app,
        on(layout.rect_of(&ObjectKey::Runner).unwrap(), 2, 1),
    );
    assert!(matches!(
        app.detail_view(),
        Some(DetailView::MergeRunner(_))
    ));
    app.close_detail();

    for (key, item) in [
        (ObjectKey::Main, SwarmItem::Main),
        (ObjectKey::Agent("a0".into()), SwarmItem::Agent("a0".into())),
    ] {
        click(&mut app, on(layout.rect_of(&key).unwrap(), 2, 1));
        assert_eq!(app.swarm_detail().map(|detail| &detail.item), Some(&item));
        app.close_detail();
    }

    let t1 = layout.slot(&SlotKey::Task("t1".into())).unwrap().rect;
    click(&mut app, on(t1, 2, 0));
    assert_eq!(
        app.swarm_detail().map(|detail| &detail.item),
        Some(&SwarmItem::Task("t1".into()))
    );
    draw(&mut app, &crate::Theme::cyber());
    assert_eq!(app.hosted_canvas(), None, "the view covers the swarm");
    let _ = app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.detail_view(), None);
    assert_eq!(app.chat_tab(), ChatTab::Swarm);
    draw(&mut app, &crate::Theme::cyber());
    assert!(app.hosted_canvas().is_some(), "SWARM is back");
}

#[test]
fn the_view_unfolds_over_the_fold_motion() {
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let mut app = swarm_app();
    app.set_frame_time(Some(t0));
    draw(&mut app, &crate::Theme::cyber());
    app.open_swarm_item(SwarmItem::Main);
    assert!(app.swarm_animating(), "frames keep coming while it opens");
    let detail = app.swarm_detail().unwrap().clone();
    assert!(detail.unfolded(t0) < f32::EPSILON);
    assert!((detail.unfolded(t0 + aura_ui::design::FOLD) - 1.0).abs() < f32::EPSILON);
    app.set_frame_time(Some(t0 + Duration::from_secs(1)));
    draw(&mut app, &crate::Theme::cyber());
    assert!(!app.swarm_animating());
}
