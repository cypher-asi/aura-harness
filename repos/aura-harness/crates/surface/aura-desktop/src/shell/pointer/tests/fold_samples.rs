//! A sample of the collapsibles, each folded and opened again by a click:
//! both ways the rows move smoothly, through the one fold motion
//! (`aura_ui::design::FoldMotion`, running a third of the way in and over
//! once `FOLD` is), and the collapsible the component recorded under the
//! click (`FoldControl`) changed how far it is open. The rest of the index
//! (`aura-ui-terminal/COLLAPSIBLES.md`) is covered by `fold_motion.rs`,
//! `side_folds.rs` and `chat_folds.rs`.

use super::fold_motion::{channel, channel_stage, fold_at_past, label_cell, pane_area};
use super::*;
use aura_ui::events::{
    AgentSummary, BenchStatus, BenchView, ChannelCommand, ChannelPostAuthor, ChannelPostView,
    ChannelSummary, LogRunView, LogStatus, LogStepView, LogTurnView, LogView, MailView,
};
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// How a sample is clicked and read: what it is, the panel it is in,
/// whether its component records it (else its chevron flipping starts the
/// motion), and how many columns past where names start its moving rows
/// are read (past a tree's guides).
struct Sample<'a> {
    what: &'a str,
    pane: Pane,
    recorded: bool,
    skip: u16,
}

impl<'a> Sample<'a> {
    const fn recorded(what: &'a str, pane: Pane) -> Self {
        Self {
            what,
            pane,
            recorded: true,
            skip: 0,
        }
    }

    const fn by_chevron(what: &'a str, pane: Pane) -> Self {
        Self {
            recorded: false,
            ..Self::recorded(what, pane)
        }
    }
}

/// Click the collapsible `at` gives twice, folding it and opening it
/// again (or the other way round). A recorded one has its extent flipped
/// by each click.
fn both_ways(stage: &mut Stage, sample: &Sample<'_>, at: impl Fn(&Stage) -> Position) {
    let Sample {
        what,
        pane,
        recorded,
        skip,
    } = *sample;
    for round in ["first click", "second click"] {
        let label = format!("{what}, {round}");
        let at = at(stage);
        let area = pane_area(stage, pane);
        let control = stage.shell.tabs.front().tui.fold_control_at(at);
        assert_eq!(
            control.is_some(),
            recorded,
            "{label}: recorded under the click"
        );
        let seen = fold_at_past(stage, at, area, skip);
        seen.assert_smooth(&label);
        assert_eq!(
            seen.moving,
            [true, false],
            "{label}: the one fold motion, for FOLD"
        );
        if let Some(control) = control {
            let tui = &stage.shell.tabs.front().tui;
            let now = tui.fold_control(control.key).expect("still drawn");
            assert_ne!(now.extent, control.extent, "{label}: its extent flipped");
        }
    }
}

/// An agent that is not at work, in `project`, `depth` levels down.
fn idle(id: &str, project: &str, depth: usize) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        depth,
        project: Some(project.into()),
        ..AgentSummary::default()
    }
}

#[test]
fn a_project_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            idle("a1", "aura-harness", 0),
            idle("a2", "aura-harness", 0),
            idle("a3", "website", 0),
        ]),
        UiCommand::SetActiveAgent("a3".into()),
    ]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Projects));
    stage.draw();
    both_ways(
        &mut stage,
        &Sample::recorded("AURA-HARNESS", Pane::Agents),
        |stage| label_cell(stage, "AURA-HARNESS"),
    );
}

#[test]
fn a_channel_group_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    let channel = |slug: &str| ChannelSummary {
        id: slug.into(),
        slug: slug.into(),
        coordinator_id: format!("co-{slug}"),
        ..ChannelSummary::default()
    };
    let channels = ["zode", "acme", "globex", "initech"].map(channel).to_vec();
    stage.shell.commands([UiCommand::SetChannels(channels)]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    let id = tui.add_channel_group().expect("room for a group");
    assert!(tui.rename_channel_group(&id, "companies"));
    for slug in ["acme", "globex"] {
        assert!(tui.move_channel_to_group(slug, Some(&id)));
    }
    stage.draw();
    both_ways(
        &mut stage,
        &Sample::recorded("COMPANIES", Pane::Agents),
        |stage| label_cell(stage, "COMPANIES"),
    );
}

#[test]
fn a_history_day_folds_and_opens_with_the_one_motion() {
    let mut stage = channel_stage(SidePanelTab::ChannelHistory, channel(0));
    let now = aura_core_types::time::now_ms();
    let day = 24 * 60 * 60 * 1000;
    let post = |seq: u64, at_ms: u64| ChannelPostView {
        seq,
        author: ChannelPostAuthor::User,
        text: format!("Post {seq}"),
        at_ms,
        ..ChannelPostView::default()
    };
    stage
        .shell
        .commands([UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".into(),
            posts: vec![
                post(1, now - day),
                post(2, now - day + 1_000),
                post(3, now - 2_000),
                post(4, now - 1_000),
            ],
        })]);
    stage.draw();
    both_ways(
        &mut stage,
        &Sample::recorded("TODAY", Pane::Side),
        |stage| label_cell(stage, "TODAY"),
    );
}

#[test]
fn a_benchmark_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    let mut root = idle("b1", "bench", 0);
    root.name = "Compare #1".into();
    stage.shell.commands([
        UiCommand::SetAgents(vec![root, idle("b2", "bench", 1), idle("b3", "bench", 1)]),
        UiCommand::BenchList {
            benches: vec![
                BenchView {
                    id: "b1".into(),
                    name: "Compare #1".into(),
                    title: "fix the parser".into(),
                    status: BenchStatus::Done,
                    ..BenchView::default()
                },
                BenchView {
                    id: "b9".into(),
                    name: "Compare #2".into(),
                    title: "speed the lexer".into(),
                    status: BenchStatus::Done,
                    ..BenchView::default()
                },
            ],
        },
    ]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Bench));
    stage.draw();
    // A benchmark folds by a click on its icon column, here on its second
    // row: the first row's cells take the search row's clicks, as BENCH
    // lays its search out an item (two rows) tall.
    // Its agents' names start past their tree's guides, `├── `.
    let sample = Sample {
        skip: 4,
        ..Sample::recorded("a benchmark", Pane::Agents)
    };
    both_ways(&mut stage, &sample, |stage| {
        let at = label_cell(stage, "fix the parser");
        let tui = &stage.shell.tabs.front().tui;
        let control = tui.fold_controls().iter().find(|c| c.anchor.y == at.y);
        let hit = control.expect("the benchmark is recorded").hit;
        Position::new(hit.x + 1, at.y + 1)
    });
}

/// A run log of the agent on screen with two turns of two steps each.
fn run_log() -> LogView {
    let step = |seq: u64| LogStepView {
        seq,
        kind: "model".into(),
        label: format!("step {seq}"),
        json: format!("{{\"seq\":{seq}}}"),
        ..LogStepView::default()
    };
    let turn = |n: u32, steps: Vec<LogStepView>| LogTurnView {
        turn: n,
        steps,
        status: LogStatus::Ok,
        json: format!("{{\"turn\":{n}}}"),
        ..LogTurnView::default()
    };
    LogView {
        agent_id: "a1".into(),
        path: "/tmp/runs/r/log.json".into(),
        json: "{}".into(),
        runs: vec![LogRunView {
            run_id: "root".into(),
            title: "root".into(),
            turns: vec![
                turn(1, vec![step(1), step(2)]),
                turn(2, vec![step(3), step(4)]),
            ],
            json: "{}".into(),
            ..LogRunView::default()
        }],
    }
}

#[test]
fn a_run_logs_panel_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    stage.seed(false);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Chat(ChatTab::Log));
    stage.draw();
    stage
        .shell
        .commands([UiCommand::LogView(Box::new(run_log()))]);
    stage.draw();
    both_ways(
        &mut stage,
        &Sample::by_chevron("a turn's panel", Pane::Chat),
        |stage| label_cell(stage, "Turn 1"),
    );
}

/// Two messages of one thread between the agents of the run on screen.
fn mails() -> [MailView; 2] {
    let mail = |id: u64, text: &str| MailView {
        id,
        thread_id: "t1".into(),
        subject: "Review parser changes".into(),
        from_id: "a1".into(),
        from_name: "Lead".into(),
        to_id: "a2".into(),
        to_name: "scout".into(),
        text: text.into(),
        sent_ms: 1_704_200_000_000 + id * 60_000,
        ..MailView::default()
    };
    let reply = MailView {
        from_id: "a2".into(),
        from_name: "scout".into(),
        to_id: "a1".into(),
        to_name: "Lead".into(),
        reply: true,
        ..mail(2, "Found two issues.")
    };
    [
        mail(
            1,
            "Please check the tokenizer.\nAnd the lexer.\nAnd the parser.",
        ),
        reply,
    ]
}

#[test]
fn an_inbox_message_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(vec![idle("a1", "p", 0), idle("a2", "p", 1)]),
        UiCommand::SetActiveAgent("a1".into()),
    ]);
    let [first, second] = mails();
    stage
        .shell
        .commands([UiCommand::AddMail(first), UiCommand::AddMail(second)]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Records(aura_ui_terminal::RecordsTab::Inbox));
    stage.draw();
    // The thread's row shortens its subject to make room for who wrote
    // and when: `Review par… (2)  Lead ↔ scout  12:55`.
    super::support::click_on(&mut stage, "Review par");
    stage.now += Duration::from_secs(1);
    stage.draw();
    let pane = |stage: &Stage| {
        let at = label_cell(stage, "Please check");
        let tui = &stage.shell.tabs.front().tui;
        tui.pane_chrome()
            .iter()
            .find(|c| c.area.contains(at))
            .map(|c| c.pane)
    };
    let pane = pane(&stage).expect("the thread is drawn in a panel");
    both_ways(
        &mut stage,
        &Sample::by_chevron("the first message", pane),
        |stage| {
            let row = super::support::row_of(stage, "Lead → scout");
            Position::new(label_cell(stage, "Lead → scout").x, row)
        },
    );
}

/// A flow of the agent on screen, `a1`, over a coder, which gave work to
/// a helper, and a tester: a prompt and a model call each.
fn coder_flow() -> UiCommand {
    use aura_ui::events::{FlowKind, FlowLane, FlowNode, TraceNodeStatus};
    let lanes = [
        ("a1", None),
        ("c1", Some("a1")),
        ("h1", Some("c1")),
        ("t1", Some("a1")),
    ];
    let mut nodes = Vec::new();
    for (n, (agent, _)) in (0_u64..).zip(lanes) {
        for (seq, kind) in [(1, FlowKind::Prompt), (2, FlowKind::Model)] {
            nodes.push(FlowNode {
                id: format!("{agent}:{seq}"),
                agent_id: agent.into(),
                kind,
                label: format!("{agent} step {seq}"),
                status: TraceNodeStatus::Ok,
                seq,
                at_ms: 1_000 * (n + seq),
                ..FlowNode::default()
            });
        }
    }
    UiCommand::FlowLoad {
        agent_id: "a1".into(),
        lanes: (lanes.iter())
            .map(|(id, parent)| FlowLane {
                agent_id: (*id).into(),
                name: format!("Lane {id}"),
                parent: parent.map(Into::into),
                ..FlowLane::default()
            })
            .collect(),
        nodes,
    }
}

#[test]
fn a_timeline_agent_folds_and_opens_with_the_one_motion() {
    let mut stage = stage();
    stage.seed(false);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Chat(ChatTab::Time));
    stage.draw();
    stage.shell.commands([coder_flow()]);
    stage.draw();
    // The coder's row folds its helper by its chevron; the tester's row
    // under it moves.
    both_ways(
        &mut stage,
        &Sample::by_chevron("the coder's row", Pane::Chat),
        |stage| {
            let row = super::support::row_of(stage, "Lane c1");
            let cells = stage.shell.shown_row(row);
            let chevron = cells.iter().position(|cell| {
                let symbol = cell.symbol();
                symbol == aura_ui::icon::Icon::FoldOpen.hosted()
                    || symbol == aura_ui::icon::Icon::FoldClosed.hosted()
            });
            Position::new(
                u16::try_from(chevron.expect("the coder's chevron")).unwrap(),
                row,
            )
        },
    );
}
