//! MEMBERS' codes are right-aligned: the coordinator's `COO2`, a cloud
//! member's `RUS376`, a short `RE1` and the programmed agents' `MRU1` and `SUP1`
//! all end in one column, and a cloud stays just left of its own code.

use super::channels::channels_app;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::{AgentSummary, ProgrammedAgent, UiCommand};
use crate::host::{PlacementState, PlacementView};
use ratatui::buffer::Buffer;

/// `#zode` with members coded `COO2`, `RUS376` and `RE1`, the last two in
/// the cloud, then its merge runner and supervisor.
fn coded_app() -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    let member = |id: &str, definition: &str, code: &str| AgentSummary {
        id: id.to_string(),
        name: code.to_string(),
        definition: Some(definition.to_string()),
        code: Some(code.to_string()),
        ..AgentSummary::default()
    };
    let system = |member: ProgrammedAgent| AgentSummary {
        id: member.row_id("c1"),
        name: member.name().to_string(),
        definition: Some(member.name().to_string()),
        code: Some(format!("{}1", member.preferred_abbreviation())),
        system: Some(member),
        ..AgentSummary::default()
    };
    channels[0].members = vec![
        member("co", "coordinator", "COO2"),
        member("r1", "rust-engineer", "RUS376"),
        member("r2", "reviewer", "RE1"),
        system(ProgrammedAgent::MergeRunner),
        system(ProgrammedAgent::Supervisor),
    ];
    app.process_command(UiCommand::SetChannels(channels));
    app.open_channel_by_id("c1");
    for id in ["r1", "r2"] {
        app.process_command(UiCommand::SetPlacement {
            agent_id: id.to_string(),
            state: PlacementState {
                placement: PlacementView::Cloud,
                ..PlacementState::default()
            },
        });
    }
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    app
}

/// The text of row `y` from column `from` on, one entry a cell.
fn cells(buffer: &Buffer, y: u16, from: u16) -> Vec<&str> {
    (from..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// The row and the column `code` starts at, the rightmost on screen
/// right of column `from`: the side panel's.
fn code_at(buffer: &Buffer, from: u16, code: &str) -> (u16, u16) {
    let needle: Vec<String> = code.chars().map(String::from).collect();
    (0..buffer.area.height)
        .find_map(|y| {
            let row = cells(buffer, y, from);
            let at = (0..row.len().saturating_sub(needle.len() - 1))
                .rev()
                .find(|&x| (0..needle.len()).all(|k| row[x + k] == needle[k]))?;
            Some((y, from + u16::try_from(at).ok()?))
        })
        .unwrap_or_else(|| panic!("no {code:?} in the side panel"))
}

#[test]
fn every_members_code_ends_in_one_column_whatever_its_length() {
    let mut app = coded_app();
    let buffer = render_buffer(&mut app, 140);
    let side = app.areas.sandbox.expect("the side panel").x;
    let codes = ["COO2", "RUS376", "RE1", "MRU1", "SUP1"];
    let ends: Vec<u16> = codes
        .iter()
        .map(|code| {
            let (_, x) = code_at(&buffer, side, code);
            x + u16::try_from(code.len()).unwrap()
        })
        .collect();
    assert!(
        ends.iter().all(|&end| end == ends[0]),
        "codes end in one column: {codes:?} end at {ends:?}"
    );
}

#[test]
fn a_cloud_stays_just_left_of_its_own_code() {
    let mut app = coded_app();
    let buffer = render_buffer(&mut app, 140);
    let side = app.areas.sandbox.expect("the side panel").x;
    let gap = |code: &str| {
        let (y, x) = code_at(&buffer, side, code);
        let cloud = (side..x)
            .rev()
            .find(|&at| buffer[(at, y)].symbol() == "☁")
            .unwrap_or_else(|| panic!("no cloud before {code}"));
        x - cloud
    };
    assert_eq!(gap("RE1"), gap("RUS376"), "the cloud as close to RE1");
}

/// The same pod, either on the local coordinator or a cloud member.
fn pod_app(id: &str) -> crate::App {
    let mut app = coded_app();
    app.set_host_icons(true);
    app.record_runpod(
        id,
        "runpod_create_pod",
        r#"{"pod":{"id":"a","gpu":"A40","status":"RUNNING"}}"#,
    );
    app
}

#[test]
fn a_hosted_pod_sits_alone_or_immediately_before_the_cloud() {
    use crate::Icon;
    use crossterm::event::MouseEventKind;

    for (id, code, cloud) in [
        ("co", "COO2", false),
        ("r1", "RUS376", true),
        ("r2", "RE1", true),
    ] {
        let mut app = pod_app(id);
        let buffer = render_buffer(&mut app, 140);
        let side = app.areas.sandbox.unwrap().x;
        let (y, x) = code_at(&buffer, side, code);
        let chip = (side..x)
            .find(|&at| buffer[(at, y)].symbol() == Icon::Chip.hosted())
            .expect("a chip on the pod owner's row");
        let vm = if cloud { Icon::Cloud.hosted() } else { " " };
        assert_eq!(buffer[(chip + 2, y)].symbol(), vm);
        let (_, other) = code_at(&buffer, side, "RE1");
        assert_eq!(x + u16::try_from(code.len()).unwrap(), other + 3);

        mouse_at(&mut app, MouseEventKind::Moved, (chip, y));
        let tooltip = render_buffer(&mut app, 140);
        row_of(&tooltip, "RunPod · A40");
        mouse_at(&mut app, MouseEventKind::Moved, (chip + 2, y));
        let away = render_buffer(&mut app, 140);
        assert!((0..away.area.height).all(|row| find_cell(&away, row, "RunPod").is_none()));
    }
}

#[test]
fn a_pod_does_not_change_the_terminal_layout() {
    let mut app = pod_app("r1");
    app.set_host_icons(false);
    let actual = render_buffer(&mut app, 140);
    let expected = render_buffer(&mut coded_app(), 140);
    let side = app.areas.sandbox.unwrap().x;
    let (y, _) = code_at(&actual, side, "RUS376");
    assert_eq!(cells(&actual, y, side), cells(&expected, y, side));
}

fn assert_placements(app: &mut crate::App, local: &str, remote: &str) {
    use crate::Icon;
    let buffer = render_buffer(app, 140);
    let side = app.areas.sandbox.unwrap().x;
    for (code, expected) in [("COO2", local), ("RUS376", remote), ("RE1", "V")] {
        let (y, _) = code_at(&buffer, side, code);
        let actual: String = cells(&buffer, y, side)
            .into_iter()
            .filter_map(|cell| {
                if cell == Icon::Chip.hosted() {
                    Some('P')
                } else if cell == Icon::Cloud.hosted() {
                    Some('V')
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(actual, expected, "placement for {code}");
    }
}

fn call(app: &mut crate::App, member: &str, name: &str, result: &str, success: bool) {
    use crate::events::ToolData;
    for command in [
        UiCommand::ShowTool(ToolData {
            id: "id".into(),
            name: name.into(),
            args: String::new(),
        }),
        UiCommand::CompleteTool {
            id: "id".into(),
            result: result.into(),
            success,
        },
        UiCommand::Complete,
    ] {
        app.process_command(UiCommand::ForAgent {
            agent_id: member.into(),
            command: Box::new(command),
        });
    }
}

#[test]
fn rendered_member_placements_follow_only_successful_member_lifecycle_events() {
    let mut app = coded_app();
    app.set_host_icons(true);
    assert_placements(&mut app, "", "V");
    let create = r#"{"pod":{"id":"a","status":"RUNNING"}}"#;
    call(&mut app, "co", "runpod_create_pod", create, false);
    assert_placements(&mut app, "", "V");
    call(&mut app, "co", "runpod_create_pod", create, true);
    call(
        &mut app,
        "r1",
        "runpod_pod_action",
        r#"{"action":"start","pod":{"id":"b"}}"#,
        true,
    );
    call(
        &mut app,
        "r2",
        "runpod_list_pods",
        r#"{"pods":[{"id":"a"},{"id":"b"}]}"#,
        true,
    );
    assert_placements(&mut app, "P", "PV");
    call(
        &mut app,
        "co",
        "runpod_terminate_pod",
        r#"{"terminated":"a"}"#,
        true,
    );
    call(
        &mut app,
        "r1",
        "runpod_pod_action",
        r#"{"action":"stop","pod":{"id":"b"}}"#,
        true,
    );
    assert_placements(&mut app, "", "V");
}
