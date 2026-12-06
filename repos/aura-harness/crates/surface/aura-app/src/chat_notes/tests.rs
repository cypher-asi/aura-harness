use super::*;
use aura_ui::events::{BootLogLine, BootStageState};

fn boot(id: &str, update: BootUpdate) -> UiCommand {
    UiCommand::Boot {
        id: id.into(),
        update,
    }
}

fn stage(key: &str, state: BootStageState) -> BootUpdate {
    BootUpdate::Stage {
        key: key.into(),
        label: key.into(),
        state,
    }
}

fn log(range: std::ops::Range<usize>) -> BootUpdate {
    BootUpdate::Log(
        range
            .map(|i| BootLogLine {
                stderr: false,
                text: format!("line {i}"),
            })
            .collect(),
    )
}

fn at(text: &str, ms: u64) -> MessageData {
    MessageData {
        timestamp_ms: Some(ms),
        ..MessageData::new(MessageRole::User, text)
    }
}

/// Record an error, a whole boot console and a status line for `agent`.
fn record_error_and_console(notes: &ChatNotes, agent: AgentId) {
    notes.record(agent, &UiCommand::ShowError("claim failed".into()));
    notes.record(
        agent,
        &boot(
            "b1",
            BootUpdate::Begin {
                title: "Moving to the cloud".into(),
            },
        ),
    );
    notes.record(agent, &boot("b1", stage("create", BootStageState::Running)));
    notes.record(agent, &boot("b1", log(0..3)));
    notes.record(
        agent,
        &boot(
            "b1",
            BootUpdate::Progress {
                key: "create".into(),
                done: 1,
                total: 2,
            },
        ),
    );
    notes.record(
        agent,
        &boot(
            "b1",
            BootUpdate::Waiting {
                key: "create".into(),
                what: Some("boxd is creating aura-1".into()),
                limit_ms: Some(180_000),
            },
        ),
    );
    notes.record(
        agent,
        &boot("b1", stage("create", BootStageState::Done { ms: 5 })),
    );
    notes.record(
        agent,
        &boot(
            "b1",
            BootUpdate::End {
                ok: true,
                summary: "Now running in the cloud".into(),
            },
        ),
    );
    notes.record(agent, &UiCommand::SetStatus("Ready".into()));
}

#[test]
fn notices_and_consoles_come_back_as_they_were_sent() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    record_error_and_console(&notes, agent);

    let chat = ChatNotes::new(dir.path()).chat(agent);
    assert_eq!(chat.len(), 2, "{chat:?}");
    assert_eq!(chat[0].content, "error: claim failed");
    assert_eq!(chat[0].role, MessageRole::System);
    let history = chat[1].boot.as_ref().expect("a console");
    assert_eq!(history.id, "b1");
    assert!(history.elapsed_ms.is_some());
    assert!(
        !history
            .updates
            .iter()
            .any(|u| matches!(u, BootUpdate::Progress { .. })),
        "progress is not kept"
    );
    assert!(
        !history
            .updates
            .iter()
            .any(|u| matches!(u, BootUpdate::Waiting { .. })),
        "waiting lines are not kept"
    );
    let logged: Vec<&str> = history
        .updates
        .iter()
        .filter_map(|u| match u {
            BootUpdate::Log(lines) => Some(lines.iter().map(|l| l.text.as_str())),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(logged, ["line 0", "line 1", "line 2"]);
    assert!(matches!(
        history.updates.last(),
        Some(BootUpdate::End { ok: true, .. })
    ));
}

#[test]
fn a_console_left_running_by_another_process_shows_as_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    notes.record(agent, &boot("b1", stage("create", BootStageState::Running)));
    notes.record(agent, &boot("b1", log(0..2)));

    let live = notes.chat(agent);
    let updates = &live[0].boot.as_ref().unwrap().updates;
    assert!(
        matches!(updates.last(), Some(BootUpdate::Log(lines)) if lines.len() == 2),
        "running here, it goes on with the lines not written yet: {updates:?}"
    );
    assert_eq!(live[0].boot.as_ref().unwrap().elapsed_ms, None);

    let after_restart = ChatNotes::new(dir.path()).chat(agent);
    let history = after_restart[0].boot.as_ref().unwrap();
    assert!(matches!(
        history.updates.last(),
        Some(BootUpdate::End { ok: false, summary }) if summary == INTERRUPTED
    ));
}

#[test]
fn a_running_console_rebuilt_here_shows_each_steps_progress_and_wait_from_when_they_came() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    let progress = |done| BootUpdate::Progress {
        key: "snapshot".into(),
        done,
        total: 3,
    };
    let waiting = |what: Option<&str>| BootUpdate::Waiting {
        key: "snapshot".into(),
        what: what.map(Into::into),
        limit_ms: Some(5_400_000),
    };
    let builder = BootUpdate::Fact {
        key: "Builder".into(),
        value: "aura-proj-1-build".into(),
    };
    for (ms, update) in [
        (1_000, stage("create", BootStageState::Running)),
        (2_000, stage("create", BootStageState::Done { ms: 1_000 })),
        (3_000, stage("snapshot", BootStageState::Running)),
        (4_000, progress(1)),
        (5_000, waiting(Some("boxd is creating the builder"))),
        (6_000, progress(2)),
        (7_000, waiting(Some("`cargo test` on the builder"))),
        (8_000, builder.clone()),
    ] {
        notes.record_at(agent, &boot("b1", update), ms);
    }

    let history = notes.chat(agent)[0].boot.clone().unwrap();
    assert_eq!(
        history.updates[3..],
        [
            builder,
            waiting(Some("`cargo test` on the builder")),
            progress(2)
        ],
        "a wait reworded keeps when it began"
    );
    assert_eq!(history.at_ms, [1_000, 2_000, 3_000, 8_000, 5_000, 6_000]);

    notes.record_at(agent, &boot("b1", waiting(None)), 9_000);
    let history = notes.chat(agent)[0].boot.clone().unwrap();
    assert_eq!(history.updates.last(), Some(&progress(2)), "the wait ended");

    let done = stage("snapshot", BootStageState::Done { ms: 7_000 });
    notes.record_at(agent, &boot("b1", done.clone()), 10_000);
    let history = notes.chat(agent)[0].boot.clone().unwrap();
    assert_eq!(history.updates.last(), Some(&done), "{:?}", history.updates);
    assert_eq!(history.at_ms.last(), Some(&10_000));
}

#[test]
fn a_console_keeps_its_newest_log_lines() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    notes.record(agent, &boot("b1", log(0..KEPT_LOG_LINES + 10)));
    notes.record(
        agent,
        &boot(
            "b1",
            BootUpdate::End {
                ok: false,
                summary: "build failed".into(),
            },
        ),
    );
    let chat = notes.chat(agent);
    let Some(BootUpdate::Log(lines)) = chat[0].boot.as_ref().unwrap().updates.first().cloned()
    else {
        panic!("expected the log first");
    };
    assert_eq!(lines.len(), KEPT_LOG_LINES + 1);
    assert_eq!(lines[0].text, "… 10 earlier lines not kept");
    assert_eq!(lines[1].text, "line 10");
}

#[test]
fn a_long_file_is_cut_back_to_the_newest_notes() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    for i in 0..=COMPACT_AFTER {
        notes.record(agent, &UiCommand::ShowWarning(format!("w{i}")));
    }
    let chat = notes.chat(agent);
    assert_eq!(chat.len(), MAX_NOTES);
    assert_eq!(
        chat.last().map(|m| m.content.as_str()),
        Some(format!("warning: w{COMPACT_AFTER}").as_str())
    );
    let lines = std::fs::read_to_string(notes.file(agent)).unwrap();
    assert_eq!(lines.lines().count(), MAX_NOTES);
}

#[test]
fn notes_go_among_the_history_by_time() {
    let merged = interleave(
        vec![at("a", 10), at("b", 20), at("c", 30)],
        vec![at("n1", 5), at("n2", 20), at("n3", 40)],
        5,
    );
    let order: Vec<&str> = merged.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(
        order,
        ["a", "b", "n2", "c", "n3"],
        "newest 5 of n1 a b n2 c n3"
    );
}

#[test]
fn a_rebuilt_chat_keeps_the_marks_of_moved_messages() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let to = MovedTo {
        channel_id: "c2".into(),
        slug: "release".into(),
    };
    let moved = |text: &str, at_ms| {
        UiCommand::Channel(ChannelCommand::Moved {
            text: text.into(),
            at_ms,
            to: to.clone(),
        })
    };
    let notes = ChatNotes::new(dir.path());
    notes.record_at(agent, &moved("ship it", Some(1_500)), 50_000);
    notes.record_at(agent, &moved("queued words", None), 60_000);

    let history = vec![at("hello", 1_000), at("ship it", 1_200), at("bye", 70_000)];
    let chat = ChatNotes::new(dir.path()).merged(agent, history, 10);
    let rows: Vec<(&str, Option<&str>)> = (chat.iter())
        .map(|m| {
            (
                m.content.as_str(),
                m.moved.as_ref().map(|t| t.slug.as_str()),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("hello", None),
            ("ship it", Some("release")),
            ("queued words", Some("release")),
            ("bye", None),
        ]
    );
    assert!(chat.iter().all(|m| m.role == MessageRole::User));
}

/// A command typed in the terminal runs beside the record, so a rebuilt
/// chat lists it from the notes, as the record loader would.
#[test]
fn a_typed_command_comes_back_as_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let notes = ChatNotes::new(dir.path());
    notes.record_command(agent, "cd .. && ls", Path::new("/p/zer0/docs"));

    let chat = ChatNotes::new(dir.path()).chat(agent);

    assert_eq!(chat.len(), 1);
    assert_eq!(chat[0].command.as_deref(), Some("cd .. && ls"));
    assert_eq!(
        chat[0].command_dir.as_deref(),
        Some(Path::new("/p/zer0/docs")),
        "for the prompt it was typed at"
    );
    assert_eq!(chat[0].role, MessageRole::User);
    assert!(chat[0].timestamp_ms.is_some());
}

/// A command kept before its folder was still reads, without one.
#[test]
fn a_command_kept_without_its_folder_still_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentId::generate();
    let file = dir.path().join("sessions").join(agent.to_hex()).join(FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "{\"ts_ms\":5,\"kind\":\"command\",\"command\":\"ls\"}\n",
    )
    .unwrap();

    let chat = ChatNotes::new(dir.path()).chat(agent);

    assert_eq!(chat.len(), 1);
    assert_eq!(chat[0].command.as_deref(), Some("ls"));
    assert_eq!(chat[0].command_dir, None);
}
