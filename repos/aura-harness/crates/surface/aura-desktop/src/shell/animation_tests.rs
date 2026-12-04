//! How the window paces itself: an idle window wakes once a second, a
//! working agent steps the animation between ticks, and a busy window,
//! a late frame, a tab behind or a notification change that.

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
fn a_working_agent_steps_its_animation_twice_a_tick() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + ANIMATION,
        "the loading animation steps halfway to the next tick"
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
    stage.pass(Duration::from_millis(730));
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_millis(20)
    );
    // After a night asleep it does not spin through the night.
    stage.pass(Duration::from_secs(8 * 60 * 60));
    assert_eq!(stage.shell.deadline(stage.now), stage.now + ANIMATION);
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
