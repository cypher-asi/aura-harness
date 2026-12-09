//! The MEMBERS rows nest a member's subagents under it while they work,
//! as PROJECTS nests an agent's spawns: shown by default under the
//! member's `▾`, gone once the hub drops them from the list, and folded
//! under a `▸` by a click on it, with the spinner standing in for it
//! while a subagent folded away works.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};

/// A subagent of `re`, on `subtask`, working when `running`.
fn subagent(id: &str, subtask: &str, running: bool) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("Scout: {subtask}"),
        subtitle: Some(subtask.to_string()),
        depth: 1,
        running,
        ..AgentSummary::default()
    }
}

/// Send `#zode` with the coordinator, a member `re` with `subagents`
/// under it, and a member `ux`, as the hub does each time a subagent
/// starts or finishes.
fn set_subagents(app: &mut crate::App, subagents: Vec<AgentSummary>) {
    let mut channels = app.channels().to_vec();
    let member = |id: &str, name: &str| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        definition: Some(name.to_lowercase()),
        ..AgentSummary::default()
    };
    channels[0].members = std::iter::once(member("co", "Coordinator"))
        .chain(std::iter::once(member("re", "Reviewer")))
        .chain(subagents)
        .chain(std::iter::once(member("ux", "Designer")))
        .collect();
    app.process_command(UiCommand::SetChannels(channels));
}

/// `#zode` open on its coordinator's chat, with `subagents` under `re`.
pub(super) fn subagents_app(subagents: Vec<AgentSummary>) -> crate::App {
    let mut app = channels_app();
    set_subagents(&mut app, subagents);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    app
}

/// `#zode` with `re`'s one subagent `sb`, working when `running`.
pub(super) fn folded_app(running: bool) -> crate::App {
    subagents_app(vec![subagent("sb", "Read the parser", running)])
}

/// Whether `row` reads `guide`, the tree line from its member, then,
/// past the icon column (blank, or the spinner while it works), `name`.
fn nested(row: &str, guide: char, name: &str) -> bool {
    let Some(at) = row.find(guide) else {
        return false;
    };
    let after: String = row[at..].chars().skip(4).collect();
    after.starts_with(name)
}

fn row_with(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

/// A left click on the `▾` or `▸` of the member reading `name`.
fn click_marker(app: &mut crate::App, name: &str) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let buffer = render_buffer(app, 140);
    let row = row_of(&buffer, name);
    let (column, _) = find_cell(&buffer, row, "▾")
        .or_else(|| find_cell(&buffer, row, "▸"))
        .expect("a fold marker");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        mouse_at(app, kind, (column, row));
    }
}

#[test]
fn test_a_working_subagent_shows_nested_under_its_member_with_its_step() {
    let mut app = folded_app(true);
    app.process_command(UiCommand::ForAgent {
        agent_id: "sb".into(),
        command: Box::new(UiCommand::ShowTool(crate::events::ToolData {
            id: "t1".into(),
            name: "read_file".into(),
            args: r#"{"path":"src/parser.rs"}"#.into(),
        })),
    });
    let rows = render_rows(&mut app, 140);
    let member = row_with(&rows, "reviewer");
    assert!(rows[member].contains("▾  reviewer"), "{}", rows[member]);
    let name = &rows[member + 2];
    assert!(
        nested(name, '└', "Read the parser"),
        "named by its subtask, on the line from its member: {name}"
    );
    assert!(!name.contains("└──"), "the spinner, as it works: {name}");
    let step = &rows[member + 3];
    assert!(step.contains("Read parser.rs"), "{step}");
    assert_eq!(
        char_column(step, "Read parser.rs"),
        char_column(name, "Read the parser"),
        "its step lines up under its name"
    );
    assert!(
        rows[member + 4].contains("designer"),
        "{}",
        rows[member + 4]
    );
}

#[test]
fn test_subagents_of_one_member_share_its_tree_lines() {
    let mut app = subagents_app(vec![
        subagent("s1", "Read the parser", true),
        subagent("s2", "Write the tests", true),
    ]);
    let rows = render_rows(&mut app, 140);
    let first = row_with(&rows, "Read the parser");
    assert!(
        nested(&rows[first], '├', "Read the parser"),
        "{}",
        rows[first]
    );
    let line = char_column(&rows[first], "├");
    let under: Vec<char> = rows[first + 1].chars().collect();
    assert_eq!(under[line], '│', "the line runs on: {}", rows[first + 1]);
    assert_eq!(row_with(&rows, "Write the tests"), first + 2);
    assert!(nested(&rows[first + 2], '└', "Write the tests"));
}

#[test]
fn test_a_subagent_row_comes_with_its_start_and_goes_once_it_finished() {
    let mut app = subagents_app(Vec::new());
    let rows = render_rows(&mut app, 140);
    let member = row_with(&rows, "reviewer");
    assert!(rows[member].contains("●  reviewer"), "{}", rows[member]);

    set_subagents(&mut app, vec![subagent("sb", "Read the parser", true)]);
    let rows = render_rows(&mut app, 140);
    assert!(nested(&rows[member + 2], '└', "Read the parser"));

    // Done, the hub archives it and lists the channel without it.
    set_subagents(&mut app, Vec::new());
    let rows = render_rows(&mut app, 140);
    assert!(!rows.iter().any(|row| row.contains("Read the parser")));
    assert!(rows[member].contains("●  reviewer"), "{}", rows[member]);
    assert!(
        rows[member + 2].contains("designer"),
        "{}",
        rows[member + 2]
    );
}

#[test]
fn test_a_click_on_the_marker_folds_the_member_over_its_subagents() {
    let mut app = folded_app(false);
    click_marker(&mut app, "reviewer");
    let rows = render_rows(&mut app, 140);
    assert!(rows[row_with(&rows, "reviewer")].contains("▸  reviewer"));
    assert!(!rows.iter().any(|row| row.contains("Read the parser")));
    assert!(rows.iter().any(|row| row.contains("●  coordinator")));

    click_marker(&mut app, "reviewer");
    let rows = render_rows(&mut app, 140);
    assert!(rows[row_with(&rows, "reviewer")].contains("▾  reviewer"));
    assert!(rows.iter().any(|row| row.contains("Read the parser")));
}

#[test]
fn test_a_folded_member_spins_while_a_subagent_under_it_works() {
    let mut app = folded_app(true);
    click_marker(&mut app, "reviewer");
    let rows = render_rows(&mut app, 140);
    assert!(!rows.iter().any(|row| row.contains("Read the parser")));
    let row = &rows[row_with(&rows, "reviewer")];
    assert!(
        !row.contains('▸'),
        "the spinner stands in for the marker: {row}"
    );
    assert!(!row.contains('●'), "no dot: {row}");
}
