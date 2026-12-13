//! When the window wakes: the ticks, the animation steps, notices and
//! the cursor blink.

use super::*;

#[test]
fn an_idle_window_wakes_once_a_second_and_looks_the_same() {
    let mut stage = stage();
    stage.seed(false);
    // No cursor blinks in a window without the keyboard.
    stage.shell.focused(false, stage.now);
    let before = stage.shell.frame(stage.now).clone();
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1)
    );

    stage.pass(Duration::from_millis(400));
    assert!(!stage.shell.dirty(), "nothing is due yet");
    stage.pass(Duration::from_millis(600));
    assert!(stage.shell.dirty(), "the second's ticks were made up");
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1)
    );
    let after = stage.shell.frame(stage.now).clone();
    assert!(before == after, "and nothing moved: nothing to show");
}

#[test]
fn a_working_agent_retouches_between_ticks() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + ANIMATION,
        "the loading animation steps before the next tick"
    );
    stage.pass(ANIMATION - Duration::from_millis(1));
    assert!(!stage.shell.dirty());
    stage.pass(Duration::from_millis(1));
    assert!(stage.shell.dirty(), "a step turns the spinners");
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.stats.retouched, 1,
        "that step retouches the quads already on screen"
    );

    // Held up for a while, it makes the steps up and is on time again.
    stage.pass(ANIMATION * 44 + Duration::from_millis(5));
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + ANIMATION - Duration::from_millis(5)
    );
    // A long sleep leaves at most one interval to the next wake.
    stage.pass(Duration::from_secs(8 * 60 * 60));
    assert!(stage.shell.deadline(stage.now) > stage.now);
    assert!(stage.shell.deadline(stage.now) <= stage.now + ANIMATION);
}

#[test]
fn a_late_frame_still_turns_the_spinner() {
    use aura_ui_terminal::animation::braille_frame;
    let mut stage = stage();
    stage.shell.stats.load = Load::fixed(AnimationPace::Once);
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);

    // A whole lap of the spinner's ten glyphs, then a gap long enough
    // that the ticks made up are clamped.
    for gap in [TICK * 10, Duration::from_secs(3)] {
        let shown = stage.shell.animation_shown;
        let before = stage.shell.tabs.front().tui.animation_frame();
        stage.pass(gap);
        let stepped = stage
            .shell
            .tabs
            .front()
            .tui
            .animation_frame()
            .wrapping_sub(before);
        assert_eq!(
            stepped % 10,
            0,
            "the UI's own frame came round to its glyph"
        );
        stage.shell.frame(stage.now);
        assert_eq!(
            stage.shell.animation_shown,
            shown.wrapping_add(MAX_SHOWN_STEPS),
            "the frame drawn moves on a couple of steps"
        );
        assert_ne!(
            braille_frame(stage.shell.animation_shown),
            braille_frame(shown),
            "so the spinner on screen turns after {gap:?}"
        );
    }
}

#[test]
fn an_agent_at_work_in_a_tab_behind_leaves_the_tab_in_front_still() {
    let mut stage = stage();
    let (events, _asked) = mpsc::channel(64);
    let restore = vec![vec!["a1".to_owned()], vec!["a3".to_owned()]];
    stage.shell.tabs = Tabs::new(events, stage.shell.tabs.settings(), restore);
    stage.shell.commands([UiCommand::SetAgents(vec![
        agent("a1", "agent01", true),
        agent("a3", "agent03", false),
    ])]);
    stage.shell.tabs.focus(1);
    assert!(!stage.shell.tabs.front().busy(), "a3 in front is idle");
    assert!(stage.shell.tabs.iter().any(Tab::busy), "a1 behind works");
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "the agent behind keeps the ticks coming, with no steps between"
    );

    stage.pass(TICK);
    stage.shell.frame(stage.now);
    stage.pass(ANIMATION);
    assert!(!stage.shell.dirty(), "nothing in front moved halfway");
}

#[test]
fn a_busy_window_steps_its_animation_only_with_the_tick() {
    let mut stage = stage();
    stage.shell.stats.load = Load::fixed(AnimationPace::Once);
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.pass(TICK);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "no steps between ticks while the window has no time for them"
    );
}

#[test]
fn a_notification_steps_the_animation_twice_with_the_tick() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.copied(3, Ok(()));
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "a step under a notification draws everything, so none between ticks"
    );
    let frame = stage.shell.tabs.front().tui.animation_frame();
    stage.pass(TICK);
    assert_eq!(
        stage.shell.tabs.front().tui.animation_frame(),
        frame.wrapping_add(2),
        "the tick takes both steps, so the animation keeps its speed"
    );
}

#[test]
fn a_notice_draws_every_frame_while_it_moves_and_wakes_the_window_to_go() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    stage.shell.copied(3, Ok(()));
    stage.shell.frame(stage.now);
    assert!(
        stage.shell.dirty(),
        "the border is on its way up: the next frame draws it further"
    );

    stage.shell.tabs.front_mut().tui.settle_notification();
    stage.shell.frame(stage.now);
    assert!(!stage.shell.dirty(), "held still, it draws no frames");
    // The terminal UI keeps the real time, which stands still here.
    let due = stage.shell.tabs.front().tui.notice_due().expect("held");
    let early = due.saturating_duration_since(stage.now) - Duration::from_millis(500);
    stage.pass(early);
    assert_eq!(
        stage.shell.deadline(stage.now),
        due,
        "the window wakes as the notice is due to go, before the next tick"
    );
    stage.shell.frame(stage.now);
    stage.pass(Duration::from_millis(501));
    assert!(stage.shell.dirty(), "and draws it going");
}

#[test]
fn the_cursor_blinks_only_while_the_window_has_the_keyboard() {
    let mut stage = stage();
    stage.seed(false);
    let on = stage.pixels();
    assert!(stage.shell.cursor.is_some(), "the input line has a cursor");
    assert_eq!(stage.shell.deadline(stage.now), stage.now + BLINK);

    stage.pass(BLINK - Duration::from_millis(1));
    assert!(!stage.shell.dirty());
    stage.pass(Duration::from_millis(1));
    assert!(stage.shell.dirty(), "half a blink on, the cursor goes");
    let off = stage.pixels();
    assert!(on != off);
    // The second's ticks come due before the cursor is back.
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1) - BLINK
    );

    stage.shell.focused(false, stage.now);
    assert!(on == stage.pixels(), "solid without the keyboard");
    // Nothing left to wake for but the second's ticks.
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1) - BLINK
    );
    stage.pass(Duration::from_millis(400));
    assert!(!stage.shell.dirty());
}

#[test]
fn a_spinner_moves_evenly_at_rest_and_on_wheel_frames() {
    use winit::event::MouseScrollDelta;
    for (wheel, pace) in [
        (false, AnimationPace::Twice),
        (true, AnimationPace::Twice),
        (true, AnimationPace::EveryOther),
    ] {
        let mut stage = stage();
        stage.shell.stats.load = Load::fixed(pace);
        stage.seed(true);
        stage.shell.frame(stage.now);
        let start = stage.shell.animation_shown;
        let mut phases = Vec::new();
        for _ in 0..12 {
            stage.pass(Duration::from_nanos(16_666_667));
            if wheel {
                stage
                    .shell
                    .wheel(MouseScrollDelta::LineDelta(0.0, 1.0), stage.now);
            }
            if wheel || stage.shell.dirty() {
                stage.shell.frame(stage.now);
            }
            phases.push(stage.shell.animation_shown - start);
        }
        assert_eq!(
            phases,
            (1..=12).collect::<Vec<_>>(),
            "wheel={wheel}, pace={pace:?}"
        );
    }
}

#[test]
fn a_delayed_paint_does_not_leave_spinner_debt_on_wheel_frames() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.frame(stage.now);
    let start = stage.shell.animation_shown;
    for _ in 0..10 {
        stage.pass(ANIMATION);
    }
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.animation_shown, start + MAX_SHOWN_STEPS);
    stage.pass(ANIMATION / 2);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.animation_shown, start + MAX_SHOWN_STEPS);
    stage.pass(ANIMATION / 2);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.animation_shown, start + MAX_SHOWN_STEPS + 1);
}
