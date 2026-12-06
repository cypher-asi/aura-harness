//! A working member's second row taking turns between what it is doing
//! and its task, and the rows that don't: one with no task, an idle one.

use super::channels::channels_app;
use super::*;
use crate::app::{offset_of, FADE_STEPS};
use crate::events::{AgentSummary, ToolData, UiCommand};
use std::time::Duration;

/// Long enough into a turn that every member shows its title, still:
/// past the first info and any offset, and past the fade.
const ON_TITLE: Duration = Duration::from_millis(8_500);
/// A cycle after [`ON_TITLE`]'s, back on the info, still.
const BACK_ON_INFO: Duration = Duration::from_millis(3_000);

const TITLE: &str = "Fix parser escapes";

/// The coordinator on screen, and four members of its channel: `r1` at
/// work on [`TITLE`], `r2` at work with no task, `r3` idle on a task and
/// `r4` idle with none. The working ones read a file.
fn rotating_app() -> crate::App {
    let member = |id: &str, code: &str, title: Option<&str>, running: bool| AgentSummary {
        id: id.to_string(),
        name: code.to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some(code.to_string()),
        title: title.map(str::to_string),
        running,
        ..AgentSummary::default()
    };
    let mut app = channels_app();
    // On a held clock: a member has worked for what a test ages it by,
    // and not for the time the test takes besides.
    app.hold_frame_time();
    let mut channels = app.channels().to_vec();
    channels[0].members = vec![
        member("co", "CO", None, false),
        member("r1", "REN1", Some(TITLE), true),
        member("r2", "REN2", None, true),
        member("r3", "REN3", Some("Write the docs"), false),
        member("r4", "REN4", None, false),
    ];
    app.process_command(UiCommand::SetChannels(channels));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    for agent in ["r1", "r2"] {
        app.process_command(UiCommand::ForAgent {
            agent_id: agent.to_string(),
            command: Box::new(UiCommand::ShowTool(ToolData {
                id: format!("{agent}-t1"),
                name: "read_file".to_string(),
                args: r#"{"path":"src/parser.rs"}"#.to_string(),
            })),
        });
    }
    app
}

/// The second row of the member with `code`.
fn status_of(app: &mut crate::App, code: &str) -> String {
    let rows = render_rows(app, 140);
    let at = rows
        .iter()
        .position(|row| row.contains(code))
        .unwrap_or_else(|| panic!("no {code:?} in:\n{}", rows.join("\n")));
    rows[at + 1].clone()
}

#[test]
fn a_working_member_turns_from_its_step_to_its_task_and_back() {
    let mut app = rotating_app();
    assert!(status_of(&mut app, "REN1").contains("Read parser.rs"));
    app.age_member_work("r1", ON_TITLE);
    let status = status_of(&mut app, "REN1");
    assert!(status.contains(TITLE), "{status}");
    assert!(!status.contains("Read parser.rs"), "{status}");
    app.age_member_work("r1", BACK_ON_INFO);
    assert!(status_of(&mut app, "REN1").contains("Read parser.rs"));
}

#[test]
fn a_member_with_no_task_shows_its_step_alone() {
    let mut app = rotating_app();
    for by in [Duration::ZERO, ON_TITLE, BACK_ON_INFO] {
        app.age_member_work("r2", by);
        let status = status_of(&mut app, "REN2");
        assert!(status.contains("Read parser.rs"), "after {by:?}: {status}");
    }
}

#[test]
fn an_idle_member_shows_its_task_else_idle() {
    let mut app = rotating_app();
    for by in [Duration::ZERO, ON_TITLE, BACK_ON_INFO] {
        app.age_member_work("r3", by);
        app.age_member_work("r4", by);
        assert!(status_of(&mut app, "REN3").contains("Write the docs"));
        assert!(status_of(&mut app, "REN4").contains("Idle"));
    }
}

#[test]
fn a_turn_to_the_task_fades_in_without_a_swipe() {
    let mut app = rotating_app();
    render_rows(&mut app, 140);
    app.expire_status_slides();
    // Two of the fade's four steps in.
    let fading = Duration::from_millis(6_000 + 250) + offset_of("r1");
    app.age_member_work("r1", fading);
    let buffer = render_buffer(&mut app, 140);
    assert!(app.text_slides().is_empty(), "{:?}", app.text_slides());
    assert!(!app.status_sliding());

    let theme = test_theme();
    // The list's second tier, as every member's status row is drawn.
    let muted = theme.colors.list_secondary;
    let (_, style) = find_cell(&buffer, row_of(&buffer, TITLE), TITLE).expect("the title");
    let faded = crate::animation::fade_color(muted, (2, FADE_STEPS), &theme);
    assert_ne!(faded, muted, "the theme's gray is not the background");
    assert_eq!(style.fg, Some(faded));

    app.age_member_work("r1", Duration::from_millis(500));
    let buffer = render_buffer(&mut app, 140);
    let (_, style) = find_cell(&buffer, row_of(&buffer, TITLE), TITLE).expect("the title");
    assert_eq!(style.fg, Some(muted), "faded in");
}

#[test]
fn an_idle_channel_asks_for_no_frames() {
    let mut app = rotating_app();
    let mut channels = app.channels().to_vec();
    for member in &mut channels[0].members {
        member.running = false;
    }
    app.process_command(UiCommand::SetChannels(channels));
    for agent in ["r1", "r2"] {
        app.process_command(UiCommand::ForAgent {
            agent_id: agent.to_string(),
            command: Box::new(UiCommand::Complete),
        });
    }
    render_rows(&mut app, 140);
    // The tick after the turns ended clears what they left on screen.
    app.clear_notification();
    app.tick();
    app.take_redraw();
    for tick in 0..40 {
        app.tick();
        assert!(!app.take_redraw(), "tick {tick}");
    }
    assert!(!app.animating());
}
