use super::*;

fn step(id: &str) -> Named {
    Named::Step {
        id: id.to_string(),
        shortened: false,
    }
}

/// Draw `agent`'s row as `shown`, naming `named`, in a frame of its own.
fn frame(
    now: &mut NowState,
    agent: &str,
    named: Option<&Named>,
    shown: &str,
) -> Option<(String, String, f32)> {
    now.start_frame();
    now.advance(agent, named, shown.to_string(), true)
}

fn ago(by: Duration) -> Instant {
    Instant::now()
        .checked_sub(by)
        .expect("the clock goes back that far")
}

#[test]
fn a_row_seen_first_starts_still() {
    let mut now = NowState::default();
    assert_eq!(frame(&mut now, "a", Some(&step("t1")), "Read a.rs"), None);
    assert!(!now.sliding());
}

#[test]
fn a_new_step_slides_in_and_a_newer_one_restarts_from_the_line_coming_in() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&Named::Resting), "Working…");
    let (from, to, t) = frame(&mut now, "a", Some(&step("t1")), "Read a.rs").expect("a swipe");
    assert_eq!((from.as_str(), to.as_str()), ("Working…", "Read a.rs"));
    assert!((0.0..1.0).contains(&t), "{t}");
    assert!(now.sliding());

    let (from, to, _) = frame(&mut now, "a", Some(&step("t2")), "Edit b.rs").expect("a swipe");
    assert_eq!((from.as_str(), to.as_str()), ("Read a.rs", "Edit b.rs"));
}

#[test]
fn text_that_changes_under_the_same_step_just_changes() {
    let mut now = NowState::default();
    let (t1, t2) = (step("t1"), step("t2"));
    frame(&mut now, "a", Some(&t1), "Ran cargo test -p aura-ui…");
    assert_eq!(
        frame(&mut now, "a", Some(&t1), "Ran cargo te…"),
        None,
        "a narrower panel"
    );

    // Mid-swipe, the line coming in follows the panel's width.
    frame(&mut now, "a", Some(&t2), "Read a.rs").expect("a swipe");
    let (_, to, _) = frame(&mut now, "a", Some(&t2), "Read a.…").expect("still sliding");
    assert_eq!(to, "Read a.…");
}

#[test]
fn a_row_that_names_no_step_never_slides() {
    let mut now = NowState::default();
    frame(&mut now, "a", None, "Waking · 18s");
    assert_eq!(frame(&mut now, "a", None, "Waking · 19s"), None, "a clock");
    assert_eq!(
        frame(&mut now, "a", Some(&step("t1")), "Read a.rs"),
        None,
        "into a step"
    );
    assert_eq!(
        frame(&mut now, "a", None, "Failed: no network"),
        None,
        "out of one"
    );
    assert!(!now.sliding());
}

#[test]
fn with_animations_off_the_line_snaps() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&step("t1")), "Read a.rs");
    now.start_frame();
    assert_eq!(
        now.advance("a", Some(&step("t2")), "Edit b.rs".to_string(), false),
        None
    );
    assert!(!now.sliding());
}

#[test]
fn a_row_drawn_again_after_a_frame_without_it_starts_still() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&step("t1")), "Read a.rs");
    // A frame that doesn't draw the members.
    now.start_frame();
    assert_eq!(frame(&mut now, "a", Some(&step("t2")), "Edit b.rs"), None);
}

#[test]
fn a_swipe_keeps_frames_coming_until_one_shows_the_new_line_still() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&step("t1")), "Read a.rs");
    frame(&mut now, "a", Some(&step("t2")), "Edit b.rs").expect("a swipe");
    now.motion.get_mut("a").unwrap().started = ago(SLIDE);
    assert!(now.sliding(), "no frame has shown the new line still yet");
    assert_eq!(frame(&mut now, "a", Some(&step("t2")), "Edit b.rs"), None);
    assert!(!now.sliding());

    // One no frame draws stops asking for them after twice the swipe.
    frame(&mut now, "a", Some(&step("t3")), "Ran tests").expect("a swipe");
    now.motion.get_mut("a").unwrap().started = ago(SLIDE * 2);
    assert!(!now.sliding());
}

#[test]
fn a_shorter_line_is_kept_for_its_own_step() {
    let mut now = NowState::default();
    assert!(!now.asked("a", "t1"));
    now.remember("a", "t1", None);
    assert!(now.asked("a", "t1"));
    assert_eq!(now.shorter("a", "t1"), None);

    // Answers can come in any order.
    now.remember("a", "t2", Some("Running the tests".to_string()));
    now.remember("a", "t1", Some("Reading the parser".to_string()));
    assert_eq!(now.shorter("a", "t1"), Some("Reading the parser"));
    assert_eq!(now.shorter("a", "t2"), Some("Running the tests"));
    assert_eq!(now.shorter("b", "t1"), None);

    for k in 0..ASKED_KEPT {
        now.remember("a", &format!("s{k}"), None);
    }
    assert!(!now.asked("a", "t1"), "only the latest steps are kept");
}

#[test]
fn a_member_no_frame_draws_is_forgotten() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&step("t1")), "Ran a long command");
    now.remember("a", "t1", Some("Running".to_string()));
    now.start_frame();
    assert!(now.asked("a", "t1"), "drawn in the frame before");
    now.start_frame();
    assert!(!now.asked("a", "t1"));
    assert!(now.motion.is_empty());
}
