//! A channel's MEMBERS with many members at work, in the window: ten
//! seconds of their streams on the window's clock, the frames it renders
//! in full against those that only retouch the spinners' quads, and the
//! rows it paints anew. `AURA_MEMBERS_AGENTS` sets the members (24).

use super::{report, stage, Stage};
use crate::shell::{ANIMATION, TICK};
use aura_ui::events::{
    ActivityData, AgentSummary, ChannelSummary, MessageData, MessageRole, ToolData, UiCommand,
};
use aura_ui_terminal::LastSelection;
use std::time::{Duration, Instant};

/// Ten seconds of the window's halfway steps.
const STEPS: usize = 400;

fn member_id(i: usize) -> String {
    format!("m{i:03}")
}

/// Member `i`, at work, three in four on a task.
fn member(i: usize) -> AgentSummary {
    AgentSummary {
        id: member_id(i),
        name: format!("RE{i}: rust-engineer"),
        definition: Some("rust-engineer".into()),
        code: Some(format!("RE{i}")),
        title: (i % 4 != 3).then(|| format!("Fix the parser's escapes, part {i}")),
        running: true,
        ..AgentSummary::default()
    }
}

fn to(i: usize, command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: member_id(i),
        command: Box::new(command),
    }
}

/// A chat of 600 messages: a prompt, a tool call and a reply.
fn history() -> Vec<MessageData> {
    (0..600)
        .map(|k| match k % 3 {
            0 => MessageData::new(MessageRole::User, format!("Fix escape {k}")),
            1 => MessageData {
                activity: Some(ActivityData::Tool {
                    id: format!("old{k}"),
                    name: "read_file".into(),
                    args: r#"{"path":"src/parser.rs"}"#.into(),
                    result: Some("fn parse() {}\n".repeat(20)),
                    is_error: false,
                    duration_ms: Some(40),
                    policy: None,
                }),
                ..MessageData::new(MessageRole::Assistant, "")
            },
            _ => MessageData::new(MessageRole::Assistant, "Done; the tests pass.".repeat(8)),
        })
        .collect()
}

/// The coordinator on screen, its channel open with `count` members.
fn members_stage(count: usize) -> Stage {
    let mut stage = stage();
    stage.shell.tabs.remember(LastSelection {
        channels_in_front: true,
        channel: Some("c1".into()),
        projects: Vec::new(),
        ..LastSelection::default()
    });
    let coordinator = AgentSummary {
        id: "co".into(),
        name: "Coordinator".into(),
        definition: Some("coordinator".into()),
        ..AgentSummary::default()
    };
    let members: Vec<_> = std::iter::once(coordinator)
        .chain((0..count).map(member))
        .collect();
    stage.apply([
        UiCommand::SetAgents(members.clone()),
        UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "co".into(),
            members,
            ..ChannelSummary::default()
        }]),
        UiCommand::SetActiveAgent("co".into()),
    ]);
    for i in 0..count {
        stage.apply([
            to(i, UiCommand::LoadConversation(history())),
            to(i, UiCommand::TurnStarted { prompt: None }),
        ]);
    }
    stage
}

/// What member `i` sends on halfway step `step`: a chunk of its reply
/// while it writes, then a tool for a while, every 32 steps.
fn step_commands(i: usize, step: usize) -> Vec<UiCommand> {
    let tool = format!("t{i}-{}", (step + i) / 32);
    let commands = match (step + i) % 32 {
        0 => vec![UiCommand::StartThinking],
        6 => vec![UiCommand::FinishThinking, UiCommand::StartStreaming],
        7..=15 => vec![UiCommand::AppendText("Some words. ".into())],
        16 => vec![
            UiCommand::FinishStreaming,
            UiCommand::ShowTool(ToolData {
                id: tool,
                name: "read_file".into(),
                args: format!(r#"{{"path":"src/parser_{i}.rs"}}"#),
            }),
        ],
        31 => vec![UiCommand::CompleteTool {
            id: tool,
            result: "fn parse() {}".into(),
            success: true,
        }],
        _ => Vec::new(),
    };
    commands.into_iter().map(|command| to(i, command)).collect()
}

#[derive(Default)]
struct Window {
    frames: Vec<Duration>,
    rendered: usize,
    retouched: usize,
    rows: usize,
}

/// Ten seconds of `count` members at work, a frame at every step the
/// window wakes for that it says looks different.
fn run(stage: &mut Stage, count: usize) -> Window {
    let mut out = Window::default();
    for step in 0..STEPS {
        stage.now += ANIMATION;
        let commands: Vec<_> = (0..count).flat_map(|i| step_commands(i, step)).collect();
        stage.shell.commands(commands);
        stage.shell.advance(stage.now);
        if !stage.shell.dirty() {
            continue;
        }
        let (_, retouch) = stage.shell.kept();
        let started = Instant::now();
        stage.shell.frame(stage.now);
        out.frames.push(started.elapsed());
        if retouch {
            out.retouched += 1;
        } else {
            out.rendered += 1;
            out.rows += stage.shell.painter.built();
        }
    }
    out
}

/// Ten seconds of a channel's members at work in the window.
#[test]
#[ignore = "benchmark"]
fn members_timings() {
    let count = std::env::var("AURA_MEMBERS_AGENTS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(24);
    let mut stage = members_stage(count);
    let mut window = run(&mut stage, count);
    let seconds = (ANIMATION * u32::try_from(STEPS).unwrap_or(0)).as_secs();
    println!(
        "{count} members, {seconds} s at a tick of {} ms: {} full renders, {} retouches, \
         {} rows painted anew",
        TICK.as_millis(),
        window.rendered,
        window.retouched,
        window.rows,
    );
    report("  frame", &mut window.frames);
    if std::env::var("AURA_MEMBERS_SCREEN").is_ok() {
        println!("{}", stage.shell.text());
    }
}
