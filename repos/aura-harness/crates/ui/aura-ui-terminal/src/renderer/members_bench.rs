//! What a channel's MEMBERS cost with many members at work: applying a
//! tick's worth of their streams, drawing the whole screen, drawing
//! MEMBERS alone, the status lines each frame reads from the chats and
//! the MEMBERS rows each frame changes, the ticks a status swipe turns
//! into full renders, and how often an idle channel asks for a frame:
//! `cargo test --release -p aura-ui-terminal --lib -- --ignored --nocapture members_timings`.
//!
//! `AURA_MEMBERS_AGENTS` lists the member counts to try (default `24,48`)
//! and `AURA_MEMBERS_HISTORY` the messages each chat holds (default 600).
//! MEMBERS alone is timed twice: as it is, and reading every member's
//! line from its chat every frame, as before the lines were kept.

use super::channel_side::render_channel_members;
use crate::app::{AgentsTab, PaneTab};
use crate::events::{
    ActivityData, AgentSummary, ChannelSummary, MessageData, MessageRole, ToolData, UiCommand,
};
use crate::{App, Theme};
use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect, Terminal};
use std::time::{Duration, Instant};

/// The screen, as a laptop's window holds it.
const SIZE: (u16, u16) = (200, 60);
/// The right column's MEMBERS panel, drawn alone.
const PANEL: Rect = Rect::new(0, 0, 48, 58);
/// Messages each member's chat holds before it works.
fn history_len() -> usize {
    std::env::var("AURA_MEMBERS_HISTORY")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(600)
}
/// Ten seconds of 50 ms ticks.
const TICKS: usize = 200;
/// Ticks of an idle channel.
const IDLE_TICKS: usize = 100;

fn member_id(i: usize) -> String {
    format!("m{i:03}")
}

/// Member `i`: an instance of `rust-engineer`, three in four on a task.
fn member(i: usize, running: bool) -> AgentSummary {
    AgentSummary {
        id: member_id(i),
        name: format!("RE{i}: rust-engineer"),
        definition: Some("rust-engineer".into()),
        code: Some(format!("RE{i}")),
        title: (i % 4 != 3).then(|| format!("Fix the parser's escapes, part {i}")),
        running,
        ..AgentSummary::default()
    }
}

fn channel(count: usize, running: bool) -> ChannelSummary {
    let coordinator = AgentSummary {
        id: "co".into(),
        name: "Coordinator".into(),
        definition: Some("coordinator".into()),
        code: Some("CO".into()),
        ..AgentSummary::default()
    };
    let members = (0..count).map(|i| member(i, running));
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "co".into(),
        members: std::iter::once(coordinator).chain(members).collect(),
        ..ChannelSummary::default()
    }
}

/// A chat of [`history_len`] messages: a prompt, a tool call and a reply.
fn history() -> Vec<MessageData> {
    (0..history_len())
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

fn to(i: usize, command: UiCommand) -> UiCommand {
    UiCommand::ForAgent {
        agent_id: member_id(i),
        command: Box::new(command),
    }
}

/// What member `i` sends on `tick`: it thinks, writes, then runs a tool
/// for a while, every 16 ticks, the members out of step.
fn tick_commands(i: usize, tick: usize) -> Vec<UiCommand> {
    let tool = format!("t{i}-{}", (tick + i) / 16);
    let text = || UiCommand::AppendText("Some words about the parser. ".into());
    let commands = match (tick + i) % 16 {
        0 => vec![UiCommand::StartThinking],
        1 | 2 => vec![UiCommand::AppendThinking("Read on. ".into())],
        3 => vec![UiCommand::FinishThinking, UiCommand::StartStreaming],
        4..=7 => vec![text(), text(), text()],
        8 => vec![
            UiCommand::FinishStreaming,
            UiCommand::ShowTool(ToolData {
                id: tool,
                name: "read_file".into(),
                args: format!(r#"{{"path":"src/parser_{i}.rs"}}"#),
            }),
        ],
        15 => vec![UiCommand::CompleteTool {
            id: tool,
            result: "fn parse() {}".into(),
            success: true,
        }],
        _ => Vec::new(),
    };
    commands.into_iter().map(|command| to(i, command)).collect()
}

/// The coordinator on screen, its channel open with `count` members,
/// each with a long chat held, at work when `running`.
fn members_app(count: usize, running: bool) -> App {
    let mut app = App::new();
    // Spinners drawn as still marks, as the desktop draws them, so the
    // rows that change are the ones whose words or colors did.
    app.set_instanced_motion(true);
    let open = channel(count, running);
    app.process_command(UiCommand::SetAgents(open.members.clone()));
    app.process_command(UiCommand::SetChannels(vec![open]));
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    app.open_channel_by_id("c1");
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    for i in 0..count {
        app.process_command(to(i, UiCommand::LoadConversation(history())));
        if running {
            app.process_command(to(i, UiCommand::TurnStarted { prompt: None }));
        }
    }
    app
}

/// What is drawn each frame: the whole screen, or MEMBERS alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Draw {
    Screen,
    Members,
}

#[derive(Default)]
struct Run {
    apply: Vec<Duration>,
    frames: Vec<Duration>,
    computed: usize,
    changed_rows: usize,
    sliding_ticks: usize,
}

/// Draw one frame of `draw` into `terminal`: how long the draw took, and
/// the rows that changed from `last`.
fn draw_frame(
    terminal: &mut Terminal<TestBackend>,
    app: &mut App,
    draw: Draw,
    last: &mut Option<Buffer>,
) -> (Duration, usize) {
    let theme = Theme::cyber();
    let started = Instant::now();
    let drawn = terminal.draw(|frame| match draw {
        Draw::Screen => super::render(frame, app, &theme),
        Draw::Members => {
            app.start_status_frame();
            let inner = Rect::new(1, 2, PANEL.width - 2, PANEL.height - 3);
            render_channel_members(frame, PANEL, inner, app, &theme);
        }
    });
    let took = started.elapsed();
    let buffer = drawn.map(|frame| frame.buffer.clone()).unwrap_or_default();
    let changed = last.as_ref().map_or(0, |last| {
        (0..buffer.area.height)
            .filter(|&y| {
                let row = |b: &Buffer| {
                    (0..b.area.width)
                        .map(|x| b[(x, y)].clone())
                        .collect::<Vec<_>>()
                };
                row(last) != row(&buffer)
            })
            .count()
    });
    *last = Some(buffer);
    (took, changed)
}

/// Ten seconds of `count` members at work, drawn as `draw` says, every
/// line read every frame when `every_line`.
fn run(count: usize, draw: Draw, every_line: bool) -> Run {
    let size = match draw {
        Draw::Screen => SIZE,
        Draw::Members => (PANEL.width, PANEL.height),
    };
    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
    let mut app = members_app(count, true);
    app.set_now_memo_off(every_line);
    let mut last = None;
    draw_frame(&mut terminal, &mut app, draw, &mut last);
    let mut out = Run::default();
    for tick in 0..TICKS {
        let started = Instant::now();
        for i in 0..count {
            for command in tick_commands(i, tick) {
                app.process_command(command);
            }
        }
        app.tick();
        out.apply.push(started.elapsed());
        if app.take_redraw() {
            let before = app.now_lines_computed();
            let (took, changed) = draw_frame(&mut terminal, &mut app, draw, &mut last);
            out.changed_rows += changed;
            out.frames.push(took);
            out.computed += app.now_lines_computed() - before;
        }
        out.sliding_ticks += usize::from(app.status_sliding());
    }
    out
}

/// Frames an idle channel of `count` titled members asks for over
/// [`IDLE_TICKS`] ticks.
fn idle_redraws(count: usize) -> usize {
    let mut terminal = Terminal::new(TestBackend::new(SIZE.0, SIZE.1)).unwrap();
    let mut app = members_app(count, false);
    let mut last = None;
    draw_frame(&mut terminal, &mut app, Draw::Screen, &mut last);
    let mut redraws = 0;
    for _ in 0..IDLE_TICKS {
        app.tick();
        if app.take_redraw() {
            redraws += 1;
            draw_frame(&mut terminal, &mut app, Draw::Screen, &mut last);
        }
    }
    redraws
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn percentile(samples: &mut [Duration], p: usize) -> Duration {
    samples.sort();
    samples
        .get((samples.len().saturating_sub(1)) * p / 100)
        .copied()
        .unwrap_or_default()
}

#[allow(clippy::cast_precision_loss)]
fn report(count: usize) {
    let mut screen = run(count, Draw::Screen, false);
    let mut members = run(count, Draw::Members, false);
    let mut every = run(count, Draw::Members, true);
    let frames = members.frames.len().max(1);
    println!(
        "{count:>4} | apply {:.3} / {:.3} | screen {:.3} / {:.3} | members {:.3} / {:.3} \
         (every line read: {:.3} / {:.3}) | lines/frame {:.1} | rows changed/frame {:.1} | sliding ticks {}/{TICKS} | idle redraws {}/{IDLE_TICKS}",
        ms(percentile(&mut screen.apply, 50)),
        ms(percentile(&mut screen.apply, 99)),
        ms(percentile(&mut screen.frames, 50)),
        ms(percentile(&mut screen.frames, 99)),
        ms(percentile(&mut members.frames, 50)),
        ms(percentile(&mut members.frames, 99)),
        ms(percentile(&mut every.frames, 50)),
        ms(percentile(&mut every.frames, 99)),
        screen.computed as f64 / screen.frames.len().max(1) as f64,
        members.changed_rows as f64 / frames as f64,
        screen.sliding_ticks,
        idle_redraws(count),
    );
}

#[test]
#[ignore = "benchmark"]
fn members_timings() {
    let counts: Vec<usize> = std::env::var("AURA_MEMBERS_AGENTS").map_or_else(
        |_| vec![24, 48],
        |v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
    );
    println!("{TICKS} ticks of 50 ms; times in ms, p50 / p99");
    for count in counts {
        report(count);
    }
}
