use super::*;

#[test]
fn a_closed_thought_is_its_header_alone_running_or_finished() {
    let mut step = ThinkingStep {
        text: (1..=14)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
        started: None,
        duration_ms: None,
        running: true,
    };
    let draw = |step: &ThinkingStep, open| {
        texts(&activity_lines(
            &Activity::Thinking(step.clone()),
            open,
            None,
            "⠹",
            80,
            &Theme::default(),
        ))
    };
    assert_eq!(draw(&step, false), ["⠹  Thinking…"]);
    let open = draw(&step, true);
    assert_eq!(open.len(), 15, "opened, all of it: {open:?}");
    assert!(open[1].ends_with("line 1"), "{open:?}");

    step.running = false;
    step.duration_ms = Some(4200);
    assert_eq!(draw(&step, false), ["▸  Thought 4s"]);
}

#[test]
fn short_thinking_is_brief() {
    let lines = activity_lines(&thought(800), false, None, "⠹", 80, &Theme::default());
    assert_eq!(texts(&lines), ["▸  Thought briefly"]);
}

#[test]
fn a_call_awaiting_approval_says_so_instead_of_counting_up() {
    let mut activity = tool_step("edit_file", r#"{"path":"a.ts"}"#, ToolStatus::Running, None);
    if let Activity::Tool(step) = &mut activity {
        step.started = Some(std::time::Instant::now() - std::time::Duration::from_secs(90));
        step.awaiting_approval = true;
    }
    let lines = activity_lines(&activity, false, None, "⠋", 80, &Theme::default());
    let header = &texts(&lines)[0];
    assert!(header.ends_with(" · awaiting approval"), "{header}");
    assert!(!header.contains("1m"), "{header}");
}

fn running_command(output: &str) -> Activity {
    let mut activity = tool_step(
        "run_command",
        r#"{"shell_script":"cargo test"}"#,
        ToolStatus::Running,
        None,
    );
    if let Activity::Tool(step) = &mut activity {
        step.started = Some(std::time::Instant::now());
        step.live.push(output);
    }
    activity
}

#[test]
fn a_closed_running_command_is_its_header_alone_and_opened_shows_its_last_lines() {
    let last = LIVE_OUTPUT_LINES + 10;
    let output: String = (1..=last).map(|n| format!("line {n}\n")).collect();
    let activity = running_command(&output);

    let collapsed = texts(&activity_lines(
        &activity,
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    ));
    assert_eq!(collapsed.len(), 1, "{collapsed:?}");
    assert!(collapsed[0].contains("Ran cargo test"), "{collapsed:?}");

    let open = texts(&activity_lines(
        &activity,
        true,
        None,
        "⠋",
        80,
        &Theme::default(),
    ));
    let shown: Vec<&String> = open.iter().filter(|l| l.contains("│ line ")).collect();
    assert_eq!(shown.len(), LIVE_OUTPUT_LINES, "{open:?}");
    assert!(shown[0].ends_with("line 11"), "{open:?}");
    assert!(
        open.last().unwrap().ends_with(&format!("line {last}")),
        "{open:?}"
    );
    let note = open
        .iter()
        .position(|l| l.ends_with("│ … earlier output not shown"));
    let first = open.iter().position(|l| l.ends_with("│ line 11"));
    assert_eq!(
        note.map(|at| at + 1),
        first,
        "the note, then the lines: {open:?}"
    );
}

#[test]
fn an_open_running_call_shows_its_tool_and_folder_and_says_when_it_printed_nothing() {
    let open = |output: &str| {
        texts(&activity_lines(
            &running_command(output),
            true,
            None,
            "⠋",
            80,
            &Theme::default(),
        ))
    };
    let quiet = open("");
    assert_eq!(
        quiet[1..],
        [
            "   │ tool: run_command",
            "   │ $ cargo test",
            "   │ in the workspace root",
            "   │ ",
            "   │ No output yet.",
        ]
    );
    let printed = open("one\ntwo\n");
    assert_eq!(printed[5..], ["   │ one", "   │ two"], "{printed:?}");
    assert!(
        !printed.iter().any(|l| l.contains("earlier output")),
        "{printed:?}"
    );

    let mut waiting = running_command("");
    if let Activity::Tool(step) = &mut waiting {
        step.awaiting_approval = true;
    }
    let waiting = texts(&activity_lines(
        &waiting,
        true,
        None,
        "⠋",
        80,
        &Theme::default(),
    ));
    assert!(
        !waiting.iter().any(|l| l.contains("No output yet.")),
        "{waiting:?}"
    );
}

#[test]
fn a_finished_command_shows_no_live_output() {
    let mut activity = running_command("partial\n");
    if let Activity::Tool(step) = &mut activity {
        step.status = ToolStatus::Success;
    }
    let collapsed = texts(&activity_lines(
        &activity,
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    ));
    assert_eq!(collapsed.len(), 1, "{collapsed:?}");
}

#[test]
fn a_finished_thought_and_command_closed_are_their_headers_alone() {
    let thought = Activity::Thinking(ThinkingStep {
        text: (1..=6)
            .map(|n| format!("thought {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
        started: None,
        duration_ms: Some(11_000),
        running: false,
    });
    let output = (1..=6)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let command = tool_step(
        "run_command",
        r#"{"shell_script":"rg claim"}"#,
        ToolStatus::Success,
        Some(&output),
    );
    let closed = |activity: &Activity| {
        texts(&activity_lines(
            activity,
            false,
            None,
            "⠋",
            80,
            &Theme::default(),
        ))
    };
    assert_eq!(closed(&thought), ["▸  Thought 11s"]);
    let command_lines = closed(&command);
    assert_eq!(command_lines.len(), 1, "{command_lines:?}");
    assert!(
        command_lines[0].contains("Ran rg claim"),
        "{command_lines:?}"
    );
}

#[test]
fn a_long_quiet_command_says_how_long_it_printed_nothing() {
    let ago = |secs| std::time::Instant::now().checked_sub(std::time::Duration::from_secs(secs));
    let mut activity = running_command("");
    if let Activity::Tool(step) = &mut activity {
        step.started = ago(95);
    }
    let header = texts(&activity_lines(
        &activity,
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    ))
    .remove(0);
    assert!(header.ends_with(" · 1m 35s · no output 1m 35s"), "{header}");

    if let Activity::Tool(step) = &mut activity {
        step.live.push("still going\n");
    }
    let header = texts(&activity_lines(
        &activity,
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    ))
    .remove(0);
    assert!(!header.contains("no output"), "{header}");

    let mut read = tool_step("read_file", "{}", ToolStatus::Running, None);
    if let Activity::Tool(step) = &mut read {
        step.started = ago(95);
    }
    let header = texts(&activity_lines(
        &read,
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    ))
    .remove(0);
    assert!(
        !header.contains("no output"),
        "only commands print: {header}"
    );
}
