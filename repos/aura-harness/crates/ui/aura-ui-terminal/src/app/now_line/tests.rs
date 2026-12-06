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
    now.advance(agent, named, shown.to_string(), (true, t0()))
}

/// The time every frame of these tests is drawn at: time moves only as
/// a test moves a swipe's start back.
fn t0() -> Instant {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *T0.get_or_init(Instant::now)
}

fn ago(by: Duration) -> Instant {
    t0().checked_sub(by).expect("the clock goes back that far")
}

#[test]
fn a_row_seen_first_starts_still() {
    let mut now = NowState::default();
    assert_eq!(frame(&mut now, "a", Some(&step("t1")), "Read a.rs"), None);
    assert!(!now.sliding(t0()));
}

#[test]
fn a_new_step_slides_in_and_a_newer_one_restarts_from_the_line_coming_in() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&Named::Resting), "Working…");
    let (from, to, t) = frame(&mut now, "a", Some(&step("t1")), "Read a.rs").expect("a swipe");
    assert_eq!((from.as_str(), to.as_str()), ("Working…", "Read a.rs"));
    assert!((0.0..1.0).contains(&t), "{t}");
    assert!(now.sliding(t0()));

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
    assert!(!now.sliding(t0()));
}

#[test]
fn with_animations_off_the_line_snaps() {
    let mut now = NowState::default();
    frame(&mut now, "a", Some(&step("t1")), "Read a.rs");
    now.start_frame();
    assert_eq!(
        now.advance(
            "a",
            Some(&step("t2")),
            "Edit b.rs".to_string(),
            (false, t0())
        ),
        None
    );
    assert!(!now.sliding(t0()));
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
    assert!(
        now.sliding(t0()),
        "no frame has shown the new line still yet"
    );
    assert_eq!(frame(&mut now, "a", Some(&step("t2")), "Edit b.rs"), None);
    assert!(!now.sliding(t0()));

    // One no frame draws stops asking for them after twice the swipe.
    frame(&mut now, "a", Some(&step("t3")), "Ran tests").expect("a swipe");
    now.motion.get_mut("a").unwrap().started = ago(SLIDE * 2);
    assert!(!now.sliding(t0()));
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

/// `command` for `agent`'s chat.
fn to(agent: &str, command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(command),
    }
}

fn read_file(id: &str) -> UiCommand {
    UiCommand::ShowTool(crate::events::ToolData {
        id: id.into(),
        name: "read_file".into(),
        args: r#"{"path":"src/parser.rs"}"#.into(),
    })
}

/// `co` on screen, `a` and `b` at work off screen.
fn working_app() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    for agent in ["a", "b"] {
        app.process_command(to(agent, UiCommand::TurnStarted { prompt: None }));
    }
    app
}

/// `agent`'s line, and whether reading it read the chat.
fn read(app: &App, agent: &str) -> (String, bool) {
    let before = app.now_lines_computed();
    let line = app.now_line(agent).expect("a chat held");
    (line.text, app.now_lines_computed() > before)
}

#[test]
fn a_line_is_read_from_its_chat_once_while_nothing_changes() {
    let app = working_app();
    assert_eq!(read(&app, "a"), ("Thinking".to_string(), true));
    for _ in 0..3 {
        assert_eq!(read(&app, "a"), ("Thinking".to_string(), false));
    }
}

#[test]
fn only_a_command_for_its_own_chat_reads_it_again() {
    let mut app = working_app();
    read(&app, "a");
    read(&app, "b");
    app.process_command(to("b", read_file("t1")));
    assert!(!read(&app, "a").1, "b's tool leaves a alone");
    assert_eq!(read(&app, "b"), ("Read parser.rs".to_string(), true));

    app.process_command(to("a", read_file("t2")));
    assert_eq!(read(&app, "a"), ("Read parser.rs".to_string(), true));
}

#[test]
fn streamed_text_reads_the_chat_once_when_the_reply_starts() {
    let mut app = working_app();
    app.process_command(to("a", UiCommand::StartStreaming));
    assert_eq!(read(&app, "a"), ("Thinking".to_string(), true));
    app.process_command(to("a", UiCommand::AppendText("Here".into())));
    assert_eq!(read(&app, "a"), ("Writing".to_string(), true));
    for chunk in [" is", " what", " I found"] {
        app.process_command(to("a", UiCommand::AppendText(chunk.into())));
        assert_eq!(read(&app, "a"), ("Writing".to_string(), false));
    }
}

#[test]
fn a_running_tools_line_goes_stale_when_it_may_be_shortened() {
    let mut app = working_app();
    app.process_command(to("a", read_file("t1")));
    let (messages, _) = app.agent_chat("a").expect("a chat held");
    let (line, until) = app.read_now_line("a", messages, false);
    assert!(!line.can_shorten);
    let until = until.expect("stale once the tool has run a while");
    assert!(until > Instant::now() && until <= Instant::now() + ASK_AFTER);

    app.age_tools("a", ASK_AFTER * 2);
    let (messages, _) = app.agent_chat("a").expect("a chat held");
    let (line, until) = app.read_now_line("a", messages, false);
    assert!(line.can_shorten);
    assert_eq!(until, None);
}

#[test]
fn a_command_for_the_chat_on_screen_reads_it_again() {
    let mut app = working_app();
    read(&app, "a");
    app.process_command(UiCommand::SetActiveAgent("a".into()));
    assert_eq!(read(&app, "a").0, "Thinking", "the same chat, on screen");
    app.process_command(read_file("t1"));
    assert_eq!(read(&app, "a"), ("Read parser.rs".to_string(), true));
}
