//! The input box sliding down out of the Chat column when the chat panel
//! switches to TERMINAL or SWARM and back up when it switches to CHAT, a
//! frame of the display at a time, on the design system's fold motion.

// Pixel positions are small enough for an f32.
#![allow(clippy::cast_precision_loss)]

use super::support::{cell_point, click_on, click_under};
use super::*;
use crate::shell::tests::afresh;
use aura_ui::design::FOLD;
use aura_ui::events::{AgentSummary, ChannelSummary, ProgrammedAgent, ProgrammedInstance};
use aura_ui_terminal::{AgentsTab, InputSlot, SidePanelTab};

/// A click on the chat bar's `tab`, without a frame after it.
fn show(stage: &mut Stage, tab: ChatTab) {
    let at = stage
        .shell
        .chrome
        .spot(PaneTab::Chat(tab))
        .expect("the tab is drawn");
    let bar = tab_bar::height(&stage.shell.metrics);
    stage.shell.pointer_moved(Point::new(at.x, at.y + bar));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), tab);
}

/// Where the Chat column's input box sits as last drawn.
fn slot(stage: &Stage) -> InputSlot {
    stage
        .shell
        .tabs
        .front()
        .tui
        .input_slot()
        .expect("a chat column")
}

/// The window's y of the top of grid row `row`.
fn row_top(stage: &Stage, slot: InputSlot, row: u16) -> f32 {
    cell_point(stage, slot.x + 1, row).y - stage.shell.metrics.cell.height / 2.0
}

/// The pixel rows of the lines across the Chat column painted from the
/// top of the `rule` row to the bottom of the `slot`'s bottom row, top
/// to bottom: the rule wherever it is drawn, then the bottom border.
fn lines(stage: &Stage, slot: InputSlot, rule: u16) -> Vec<i32> {
    let rows = (
        row_top(stage, slot, rule),
        row_top(stage, slot, slot.bottom + 1),
    );
    lines_in(stage, slot, rows)
}

/// [`lines`] in the pixel rows `from..to`, for a frame whose list
/// stretches its rows off the grid's (SWARM's).
fn lines_in(stage: &Stage, slot: InputSlot, (from, to): (f32, f32)) -> Vec<i32> {
    let left = cell_point(stage, slot.x, 0).x;
    let right = cell_point(stage, slot.x + slot.width - 1, 0).x;
    let mut across: Vec<(i32, f32)> = Vec::new();
    let quads = &stage.shell.painter.scene().quads;
    let thin = quads.iter().filter(|quad| quad.h <= 3 && quad.w > quad.h);
    for quad in thin {
        let (x, y) = (quad.x as f32 + quad.w as f32 / 2.0, quad.y as f32);
        if !(left..right).contains(&x) || !(from..to).contains(&y) {
            continue;
        }
        match across.iter_mut().find(|(at, _)| *at == quad.y) {
            Some((_, width)) => *width += quad.w as f32,
            None => across.push((quad.y, quad.w as f32)),
        }
    }
    let mut ys: Vec<i32> = (across.into_iter())
        .filter(|&(_, width)| width >= (right - left) / 2.0)
        .map(|(y, _)| y)
        .collect();
    ys.sort_unstable();
    ys
}

/// The window as the last frame painted it, and as a frame painted
/// afresh with nothing kept, sliding or otherwise, would.
fn at_rest(stage: &Stage) -> bool {
    let mut drawn = Vec::new();
    crate::text::with(|text| {
        crate::raster::paint(stage.shell.painter.scene(), text.atlas(), &mut drawn);
    });
    drawn == afresh(&stage.shell)
}

/// Switch from `from` to `to` and check the rule slides from its row on
/// CHAT to the bottom border, or back, easing out over [`FOLD`], then
/// comes to rest as the plain frame and frames stop.
fn slides(stage: &mut Stage, from: ChatTab, to: ChatTab) {
    let settle = |stage: &mut Stage, tab: ChatTab| {
        show(stage, tab);
        stage.draw();
        stage.now += FOLD * 2;
        stage.draw();
    };
    settle(stage, ChatTab::Chat);
    let chat = slot(stage);
    let rule = chat.rule.expect("a rule on CHAT");
    let [start_y, bottom_y] = lines(stage, chat, rule)[..] else {
        panic!("the rule and the bottom border on CHAT");
    };
    settle(stage, from);
    let out = to == ChatTab::Terminal;

    show(stage, to);
    stage.draw();
    let first = lines(stage, chat, rule);
    let expected_first = if out { start_y } else { bottom_y };
    assert_eq!(first[0], expected_first, "the switch's frame: {first:?}");
    assert!(stage.shell.dirty(), "frames follow");

    stage.now += FOLD / 3;
    stage.draw();
    let part = lines(stage, chat, rule);
    let y = part[0];
    assert!(start_y < y && y < bottom_y, "{start_y} < {y} < {bottom_y}");
    let share = (y - start_y) as f32 / (bottom_y - start_y) as f32;
    let travelled = if out { share } else { 1.0 - share };
    assert!(
        travelled > 0.5,
        "eased out: {travelled} a third of the way in"
    );
    assert_eq!(*part.last().unwrap(), bottom_y, "the bottom border stays");

    stage.now += FOLD;
    stage.draw();
    assert!(!stage.shell.input_slides.sliding(stage.now), "at rest");
    assert!(!stage.shell.dirty(), "no more frames");
    let rest = lines(stage, chat, rule);
    let expected = if out {
        vec![bottom_y]
    } else {
        vec![start_y, bottom_y]
    };
    assert_eq!(rest, expected);
    assert!(at_rest(stage), "the plain frame");
}

#[test]
fn an_agents_input_box_slides_out_to_the_terminal_and_back() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    slides(&mut stage, ChatTab::Chat, ChatTab::Terminal);
    slides(&mut stage, ChatTab::Terminal, ChatTab::Chat);
}

/// `#zode`, coordinated by `m1`, open in the channels list.
fn channel_stage() -> Stage {
    channel_stage_with(Vec::new())
}

/// [`channel_stage`] with the `extra` members after `m1` and `m2`.
fn channel_stage_with(extra: Vec<AgentSummary>) -> Stage {
    let member = |id: &str| AgentSummary {
        id: id.into(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        ..AgentSummary::default()
    };
    let mut members = vec![member("m1"), member("m2")];
    members.extend(extra);
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m1".into(),
        members,
        ..ChannelSummary::default()
    };
    let mut stage = stage();
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    click_on(&mut stage, "zode");
    stage
}

#[test]
fn a_channels_input_box_slides_out_to_the_terminal_and_back() {
    let mut stage = channel_stage();
    slides(&mut stage, ChatTab::Chat, ChatTab::Terminal);
    slides(&mut stage, ChatTab::Terminal, ChatTab::Chat);
}

/// Switch to `tab` and draw that frame, then a third of a [`FOLD`] on:
/// how far the box is hidden at each, and the lines across the column in
/// the pixel `rows` part way.
fn switch_part_way(
    stage: &mut Stage,
    tab: ChatTab,
    slot: InputSlot,
    rows: (f32, f32),
) -> (f32, f32, Vec<i32>) {
    show(stage, tab);
    stage.draw();
    assert!(
        stage.shell.input_slides.sliding(stage.now),
        "a slide starts"
    );
    let start = stage.shell.input_slides.hidden(stage.now).expect("sliding");
    stage.now += FOLD / 3;
    stage.draw();
    let part = stage.shell.input_slides.hidden(stage.now).expect("sliding");
    (start, part, lines_in(stage, slot, rows))
}

/// Let the slide run out and check it leaves the plain frame.
fn comes_to_rest(stage: &mut Stage) {
    stage.now += FOLD;
    stage.draw();
    assert!(!stage.shell.input_slides.sliding(stage.now), "at rest");
    assert!(!stage.shell.dirty(), "no more frames");
    assert!(at_rest(stage), "the plain frame");
}

#[test]
fn a_channels_input_box_slides_out_to_swarm_and_back() {
    // SWARM's list is painted by the window, its rows stretched, so its
    // frame's bottom row sits a few pixels off the grid's: the slide is
    // told from the grid rows and runs on the same motion as TERMINAL's.
    let mut stage = channel_stage();
    stage.draw();
    let chat = slot(&stage);
    let rule = chat.rule.expect("a rule on CHAT");
    // Measured on CHAT's grid: SWARM's frame maps its rows elsewhere.
    let rows = (
        row_top(&stage, chat, rule),
        row_top(&stage, chat, chat.bottom + 1),
    );
    let [start_y, bottom_y] = lines_in(&stage, chat, rows)[..] else {
        panic!("the rule and the bottom border on CHAT");
    };

    let (start, part, ys) = switch_part_way(&mut stage, ChatTab::Swarm, chat, rows);
    assert!(start.abs() < f32::EPSILON, "out from in place: {start}");
    assert!(part > 0.5 && part < 1.0, "eased out: {part}");
    assert!(
        ys.first() > Some(&start_y),
        "the rule on its way down: {ys:?}"
    );
    comes_to_rest(&mut stage);
    assert_eq!(slot(&stage).rule, None, "no box on SWARM");

    let (start, part, ys) = switch_part_way(&mut stage, ChatTab::Chat, chat, rows);
    assert!(
        (start - 1.0).abs() < f32::EPSILON,
        "back from away: {start}"
    );
    assert!(part > 0.0 && part < 0.5, "eased out: {part}");
    let y = ys[0];
    assert!(start_y < y && y < bottom_y, "{start_y} < {y} < {bottom_y}");
    comes_to_rest(&mut stage);
    assert_eq!(lines_in(&stage, chat, rows), vec![start_y, bottom_y]);
}

#[test]
fn switching_back_part_way_turns_the_box_round_where_it_is() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let chat = slot(&stage);
    let rule = chat.rule.expect("a rule on CHAT");
    let start_y = lines(&stage, chat, rule)[0];

    show(&mut stage, ChatTab::Terminal);
    stage.draw();
    stage.now += FOLD / 3;
    stage.draw();
    let going = lines(&stage, chat, rule)[0];
    assert!(going > start_y);

    show(&mut stage, ChatTab::Chat);
    stage.draw();
    let turned = lines(&stage, chat, rule)[0];
    assert!(
        (turned - going).abs() <= 1,
        "no jump: {going} then {turned}"
    );
    stage.now += FOLD / 3;
    stage.draw();
    let back = lines(&stage, chat, rule)[0];
    assert!(start_y < back && back < turned, "on its way back: {back}");

    stage.now += FOLD;
    stage.draw();
    assert_eq!(lines(&stage, chat, rule)[0], start_y, "in place");
    assert!(!stage.shell.input_slides.sliding(stage.now));
    assert!(at_rest(&stage));
}

#[test]
fn another_agent_part_way_ends_the_slide_at_once() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    show(&mut stage, ChatTab::Terminal);
    stage.draw();
    stage.now += FOLD / 3;
    stage.draw();
    assert!(stage.shell.input_slides.hidden(stage.now).is_some());

    stage.created("a2", "agent02");
    stage.draw();
    assert_eq!(stage.shell.input_slides.hidden(stage.now), None);
    assert!(at_rest(&stage), "the new agent's plain frame");
}

/// `#zode` with its merge runner and supervisor on MEMBERS, the
/// supervisor's instance running, and the coordinator's chat at rest.
fn programmed_stage() -> Stage {
    let system = |agent: ProgrammedAgent, code: &str| AgentSummary {
        id: agent.row_id("c1"),
        name: agent.name().to_string(),
        code: Some(code.to_string()),
        system: Some(agent),
        ..AgentSummary::default()
    };
    let mut stage = channel_stage_with(vec![
        system(ProgrammedAgent::MergeRunner, "MRU1"),
        system(ProgrammedAgent::Supervisor, "SUP1"),
    ]);
    let supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    stage
        .shell
        .commands([UiCommand::SetProgrammedInstances(vec![supervisor])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    stage.draw();
    stage.now += FOLD * 2;
    stage.draw();
    assert!(slot(&stage).rule.is_some(), "the coordinator's box");
    stage
}

/// Click the MEMBERS row of `needle`, under its name, drawing that frame,
/// then a third of a [`FOLD`] on:
/// how far the box is hidden at each.
fn click_part_way(stage: &mut Stage, needle: &str) -> (f32, f32) {
    click_under(stage, needle);
    assert!(
        stage.shell.input_slides.sliding(stage.now),
        "{needle}: a slide"
    );
    let start = stage.shell.input_slides.hidden(stage.now).expect("sliding");
    stage.now += FOLD / 3;
    stage.draw();
    let part = stage.shell.input_slides.hidden(stage.now).expect("sliding");
    (start, part)
}

/// Open `name`'s panel from MEMBERS: the box slides away; open another
/// member's chat: it slides back.
fn programmed_panel_slides_the_box(name: &str) {
    let mut stage = programmed_stage();
    let (start, part) = click_part_way(&mut stage, name);
    assert!(start.abs() < f32::EPSILON, "out from in place: {start}");
    assert!(part > 0.5 && part < 1.0, "eased out: {part}");
    comes_to_rest(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.programmed_panel_open(), "{name}'s panel");
    assert_eq!(slot(&stage).rule, None, "no box under {name}'s panel");

    let (start, part) = click_part_way(&mut stage, "Agent m2");
    assert!(
        (start - 1.0).abs() < f32::EPSILON,
        "back from away: {start}"
    );
    assert!(part > 0.0 && part < 0.5, "eased out: {part}");
    comes_to_rest(&mut stage);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.active_agent_id(), "m2", "another agent");
    assert!(!tui.programmed_panel_open());
    assert!(slot(&stage).rule.is_some(), "the box is back");
}

#[test]
fn the_merge_runner_slides_the_box_away_and_another_agent_back() {
    programmed_panel_slides_the_box("merge-runner");
}

#[test]
fn the_supervisor_slides_the_box_away_and_another_agent_back() {
    programmed_panel_slides_the_box("supervisor");
}
