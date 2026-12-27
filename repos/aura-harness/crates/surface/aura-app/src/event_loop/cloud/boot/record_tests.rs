use serde_json::json;

use super::record::{BootRecord, MAX_WAITS, SCHEMA, TAIL_LINES};
use super::*;
use crate::app_log::journal;

fn stage(stage: BootStage, state: StageState) -> BootEvent {
    BootEvent::Stage { stage, state }
}

fn waiting(stage: BootStage, what: Option<&str>, limit_ms: Option<u64>) -> BootEvent {
    BootEvent::Waiting {
        stage,
        what: what.map(str::to_string),
        limit: limit_ms.map(Duration::from_millis),
    }
}

/// A record of console `boot`, a `kind` boot of an agent made of `byte`,
/// begun at the instant returned.
fn begun(boot: &str, kind: BootKind, byte: u8) -> (BootRecord, Instant) {
    let agent = AgentId::new([byte; 32]);
    let mut record = BootRecord::new(boot.to_string(), kind, agent, tracing::Span::none());
    let begun = Instant::now();
    record.begin_at(begun);
    (record, begun)
}

/// The end record written for console `boot`.
fn end_record(boot: &str) -> serde_json::Value {
    let written = journal::written(boot);
    let end = written.last().expect("records written");
    assert_eq!(end["event"], "end", "{written:?}");
    end.clone()
}

fn fact(key: &str, value: &str) -> BootEvent {
    BootEvent::Fact {
        key: key.into(),
        value: value.into(),
    }
}

fn stderr_line(stage: BootStage, line: &str) -> BootEvent {
    BootEvent::Log {
        stage,
        stderr: true,
        line: line.into(),
    }
}

/// A start that waited on its snapshot's build, reused its machine and
/// failed to claim it: each event at its ms after the boot began.
fn failed_start_events() -> Vec<(u64, BootEvent)> {
    let plan = vec![BootStage::Snapshot, BootStage::Create, BootStage::Claim];
    let building = |what| waiting(BootStage::Snapshot, Some(what), Some(60_000));
    let refused = StageState::Failed("the node refused".into());
    vec![
        (0, BootEvent::Plan(plan)),
        (10, stage(BootStage::Snapshot, StageState::Started)),
        (20, building("building aura-site")),
        (500, building("building aura-site: 3 of 7")),
        (9_020, waiting(BootStage::Snapshot, None, None)),
        (
            9_030,
            stage(BootStage::Snapshot, StageState::Done { ms: 9_000 }),
        ),
        (9_100, fact("machine", "aura-x (4 vCPU)")),
        (
            9_200,
            stage(BootStage::Create, StageState::Skipped("reused".into())),
        ),
        (9_300, stage(BootStage::Claim, StageState::Started)),
        (9_400, stderr_line(BootStage::Claim, "refused")),
        (12_300, stage(BootStage::Claim, refused)),
    ]
}

/// The begin and end records console `boot` writes for a retried start
/// of `agent` that ran [`failed_start_events`].
fn failed_start(boot: &str, agent: AgentId) -> (serde_json::Value, serde_json::Value) {
    let span = tracing::Span::none();
    let mut record = BootRecord::new(boot.into(), BootKind::Start, agent, span);
    record.set_cause("retry 2".into());
    let begun = Instant::now();
    record.begin_at(begun);
    for (ms, event) in &failed_start_events() {
        record.note_at(event, begun + Duration::from_millis(*ms));
    }
    let ended = begun + Duration::from_millis(12_400);
    record.end_at(Some(false), "Could not start: the node refused", ended);
    let written = journal::written(boot);
    let [begin, end] = written.as_slice() else {
        panic!("a begin and an end record: {written:?}");
    };
    (begin.clone(), end.clone())
}

#[test]
fn both_records_of_a_boot_say_who_it_was_for_and_what_ran_it() {
    let agent = AgentId::new([7; 32]);
    let (begin, end) = failed_start("boot-test-head", agent);
    for record in [&begin, &end] {
        assert_eq!(record["schema"], SCHEMA);
        assert_eq!(record["kind"], "start");
        assert_eq!(record["title"], "Starting in the cloud");
        assert_eq!(record["cause"], "retry 2");
        assert_eq!(record["agent"]["id"], agent.to_hex());
        assert_eq!(record["app"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(record["app"]["pid"], std::process::id());
        assert_eq!(record["begun_at"], begin["begun_at"]);
    }
    assert_eq!(
        (&begin["event"], &end["event"]),
        (&json!("begin"), &json!("end"))
    );
    assert!(begin["in_flight"].as_u64() >= Some(1), "{begin}");
}

#[test]
fn a_boots_end_says_how_each_stage_went_and_how_long_it_took() {
    let (_, end) = failed_start("boot-test-stages", AgentId::new([7; 32]));
    assert_eq!(
        (&end["ok"], &end["abandoned"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(end["ms"], 12_400);
    assert_eq!(end["summary"], "Could not start: the node refused");
    assert_eq!(end["plan"], json!(["snapshot", "create", "claim"]));
    assert_eq!(
        end["stages"],
        json!([
            {"stage": "snapshot", "at_ms": 10, "state": "done", "ms": 9_000, "detail": null},
            {"stage": "create", "at_ms": 9_200, "state": "skipped", "ms": null, "detail": "reused"},
            {"stage": "claim", "at_ms": 9_300, "state": "failed", "ms": 3_000, "detail": "the node refused"},
        ])
    );
    assert_eq!(
        end["failed"],
        json!({"stage": "claim", "error": "the node refused"})
    );
    assert_eq!(end["slowest"], json!({"stage": "snapshot", "ms": 9_000}));
}

#[test]
fn a_boots_end_keeps_what_it_waited_on_found_out_and_printed() {
    let (_, end) = failed_start("boot-test-found", AgentId::new([7; 32]));
    assert_eq!(
        end["waits"],
        json!([{
            "stage": "snapshot",
            "what": "building aura-site",
            "last": "building aura-site: 3 of 7",
            "at_ms": 20,
            "ms": 9_000,
            "limit_ms": 60_000,
        }])
    );
    assert_eq!(end["waited_ms"], 9_000);
    assert_eq!(end["facts"], json!({"machine": "aura-x (4 vCPU)"}));
    assert_eq!(
        end["output"],
        json!({"lines": 1, "stderr_lines": 1, "tail": ["[claim stderr] refused"]})
    );
}

#[test]
fn a_stage_begun_before_its_console_moves_the_boots_start_back_to_its_own() {
    let (mut record, begun) = begun("boot-test-lead", BootKind::Reconnect, 3);
    let at = |ms| begun + Duration::from_millis(ms);
    let what = Some("reattaching to aura-x");
    record.note_at(&waiting(BootStage::Wake, what, None), begun);
    record.note_at(&stage(BootStage::Reattach, StageState::Started), begun);
    let done = StageState::Done { ms: 860 };
    record.note_at(&stage(BootStage::Reattach, done), at(713));
    record.end_at(Some(true), "Reconnected", at(720));
    let end = end_record("boot-test-lead");
    assert_eq!((&end["ms"], &end["lead_ms"]), (&json!(867), &json!(147)));
    assert_eq!(end["stages"][0]["at_ms"], 0, "{end}");
    assert_eq!(end["stages"][0]["ms"], 860);
    assert_eq!(end["waits"][0]["at_ms"], 147, "as seen, on the moved clock");
}

#[test]
fn a_boot_dropped_before_it_ended_still_writes_its_end_as_abandoned() {
    {
        let (mut record, begun) = begun("boot-test-dropped", BootKind::Wake, 8);
        record.note_at(&stage(BootStage::Wake, StageState::Started), begun);
        let what = Some("boxd is waking aura-x");
        record.note_at(&waiting(BootStage::Wake, what, None), begun);
    }
    let end = end_record("boot-test-dropped");
    assert_eq!(
        (&end["ok"], &end["abandoned"]),
        (&json!(null), &json!(true))
    );
    assert_eq!(end["stages"][0]["state"], "running", "{end}");
    assert!(
        end["stages"][0]["ms"].is_u64(),
        "under way until the end: {end}"
    );
    assert!(end["waits"][0]["ms"].is_u64(), "{end}");
    assert!(end["summary"]
        .as_str()
        .is_some_and(|said| said.contains("dropped")));
}

#[test]
fn a_boot_that_never_began_writes_nothing() {
    let agent = AgentId::new([6; 32]);
    let span = tracing::Span::none();
    let mut record = BootRecord::new("boot-test-unbegun".into(), BootKind::Move, agent, span);
    record.end_at(Some(true), "never shown", Instant::now());
    drop(record);
    assert_eq!(
        journal::written("boot-test-unbegun"),
        Vec::<serde_json::Value>::new()
    );
}

#[test]
fn waits_past_the_cap_are_counted_not_kept() {
    let (mut record, begun) = begun("boot-test-waits", BootKind::Reconnect, 5);
    for n in 0..MAX_WAITS + 3 {
        let what = format!("try {n}");
        record.note_at(&waiting(BootStage::Claim, Some(&what), None), begun);
        let still = format!("{what}, still");
        record.note_at(&waiting(BootStage::Claim, Some(&still), None), begun);
        record.note_at(&waiting(BootStage::Claim, None, None), begun);
    }
    record.end_at(Some(true), "Reconnected", begun);
    let end = end_record("boot-test-waits");
    assert_eq!(end["waits"].as_array().map(Vec::len), Some(MAX_WAITS));
    assert_eq!(end["waits_dropped"], 3, "each dropped wait counted once");
    assert_eq!(end["waits"][0]["last"], "try 0, still");
}

#[test]
fn only_the_last_lines_of_output_are_kept_and_every_line_is_counted() {
    let (mut record, begun) = begun("boot-test-output", BootKind::Start, 4);
    for n in 0..TAIL_LINES + 5 {
        let line = BootEvent::Log {
            stage: BootStage::SyncFiles,
            stderr: n % 2 == 1,
            line: format!("line {n}"),
        };
        record.note_at(&line, begun);
    }
    record.end_at(Some(true), "Synced", begun);
    let end = end_record("boot-test-output");
    let tail = end["output"]["tail"].as_array().expect("a tail");
    assert_eq!(tail.len(), TAIL_LINES);
    assert_eq!(tail[0], "[sync_files stderr] line 5");
    assert_eq!(end["output"]["lines"], TAIL_LINES + 5);
    assert_eq!(end["output"]["stderr_lines"], (TAIL_LINES + 5) / 2);
}

/// What a test's subscriber wrote.
#[derive(Clone, Default)]
struct Logged(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logged {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A wake of `agent` shown on a console begun at the user's word, run in
/// its span; the console's id.
async fn wake_shown(agent: AgentId) -> String {
    let (commands, _ui) = tokio::sync::mpsc::channel(64);
    let console = BootConsoleUi::new(AgentUi::new(commands, agent), BootKind::Wake).cause("user");
    console
        .report(async |boot| {
            boot.run(BootStage::Wake, async { Ok::<_, String>(()) })
                .await
        })
        .await
        .expect("woke");
    console
        .end(true, "The cloud machine is awake.".into())
        .await;
    console.id.clone()
}

#[test]
fn what_runs_within_a_console_logs_in_its_span_and_its_end_sums_the_boot_up() {
    let logged = Logged::default();
    let writer = logged.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let agent = AgentId::new([9; 32]);
    let id = tracing::subscriber::with_default(subscriber, || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        // A callsite first reached on another thread, with no subscriber,
        // as this one began can stay cached as never enabled: the first
        // wake reaches every callsite, then the cache is rebuilt for this
        // subscriber and only the second wake's lines are read.
        runtime.block_on(wake_shown(agent));
        tracing::callsite::rebuild_interest_cache();
        logged.0.lock().clear();
        runtime.block_on(wake_shown(agent))
    });
    let said = String::from_utf8_lossy(&logged.0.lock()).into_owned();
    let line = |message: &str| {
        said.lines()
            .find(|line| line.contains(message))
            .unwrap_or_else(|| panic!("no {message:?} in:\n{said}"))
            .to_string()
    };
    let span = format!("boot{{id={id} kind=wake agent={agent}}}");
    for message in ["boot begun", "boot stage done", "boot ended"] {
        assert!(
            line(message).contains(&span),
            "{message} in {span}:\n{said}"
        );
    }
    assert!(line("boot begun").contains("cause=\"user\""), "{said}");
    let ended = line("boot ended");
    assert!(ended.contains("stages=\"wake "), "{ended}");
    assert!(
        ended.contains("summary=\"The cloud machine is awake.\""),
        "{ended}"
    );
}

/// A background worker holding a clone must never hold the console open.
/// All roles have the same stage stream, including the final update.
#[tokio::test]
async fn all_cloud_roles_flush_before_end_even_when_a_worker_keeps_a_reporter() {
    for kind in [
        BootKind::Move,
        BootKind::Start,
        BootKind::MergeRunner,
        BootKind::CloudHub,
        BootKind::Wake,
    ] {
        let (commands, mut ui) = tokio::sync::mpsc::channel(64);
        let console = BootConsoleUi::new(AgentUi::new(commands, AgentId::new([57; 32])), kind);
        let work = console.report(async |boot| {
            let step = boot.step(BootStage::Create);
            step.waiting("Starting the machine", Some(Duration::from_secs(30)));
            step.finish();
            boot
        });
        let worker = tokio::time::timeout(Duration::from_secs(2), work)
            .await
            .expect("foreground finished");
        assert!(!worker.is_active());
        worker.begin(BootStage::Destroy);
        console.end(true, "Ready".into()).await;
        let mut updates = Vec::new();
        while let Ok(command) = ui.try_recv() {
            let UiCommand::ForAgent { command, .. } = command else {
                continue;
            };
            if let UiCommand::Boot { id, update } = *command {
                assert_eq!(id, console.id);
                updates.push(update);
            }
        }
        assert_complete_stream(&updates);
    }
}

fn assert_complete_stream(updates: &[BootUpdate]) {
    assert!(
        matches!(
            updates,
            [
                BootUpdate::Begin { .. },
                BootUpdate::Stage {
                    state: BootStageState::Running,
                    ..
                },
                BootUpdate::Waiting {
                    limit_ms: Some(30_000),
                    ..
                },
                BootUpdate::Stage {
                    state: BootStageState::Done { .. },
                    ..
                },
                BootUpdate::End { ok: true, .. }
            ]
        ),
        "{updates:?}"
    );
}
