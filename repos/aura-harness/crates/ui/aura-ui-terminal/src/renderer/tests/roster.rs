use super::*;

// ========================================================================
// Layout
// ========================================================================

fn now_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// The default layout's app: Terminal Agent (active, idle), Researcher
/// (thinking) with its spawn `reviewer #1`, and a `reviewer` definition.
fn layout_app() -> crate::App {
    use crate::events::{AgentDefinitionSummary, AgentSummary, UiCommand};

    let now_ms = now_ms();
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(vec![
        AgentSummary {
            id: "aa".to_string(),
            name: "Terminal Agent".to_string(),
            zns_id: "0://terminal/aa".to_string(),
            is_active: true,
            record_count: 12,
            last_active: "-".to_string(),
            last_active_ms: Some(now_ms - 3 * 60 * 1000),
            ..Default::default()
        },
        AgentSummary {
            id: "bb".to_string(),
            name: "Researcher".to_string(),
            zns_id: "0://terminal/bb".to_string(),
            is_active: false,
            record_count: 0,
            last_active: "-".to_string(),
            running: true,
            ..Default::default()
        },
        AgentSummary {
            id: "cc".to_string(),
            name: "reviewer #1".to_string(),
            zns_id: "0://terminal/cc".to_string(),
            definition: Some("reviewer".to_string()),
            depth: 1,
            ..Default::default()
        },
    ]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        AgentDefinitionSummary {
            name: "reviewer".to_string(),
            description: "Reviews diffs".to_string(),
            ..Default::default()
        },
    ]));
    app
}

/// The default layout's app and its rows, drawn 200 wide.
fn drawn_layout() -> (crate::App, Vec<String>) {
    let mut app = layout_app();
    let rows = render_rows(&mut app, 200);
    (app, rows)
}

/// Indices of the rows that contain `needle`.
fn rows_with(rows: &[String], needle: &str) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| r.contains(needle))
        .map(|(i, _)| i)
        .collect()
}

/// The rows of the default layout's projects list.
struct LayoutRows {
    terminal_project: usize,
    terminal_agent: usize,
    researcher_project: usize,
    researcher_agent: usize,
    new_project: usize,
}

fn layout_rows(rows: &[String]) -> LayoutRows {
    // A project row shows its first agent's name in capitals.
    let [terminal_project] = rows_with(rows, "TERMINAL AGENT")[..] else {
        panic!("expected one project row for Terminal Agent");
    };
    let [terminal_agent] = rows_with(rows, "Terminal Agent")[..] else {
        panic!("expected one agent row for Terminal Agent");
    };
    let [researcher_project] = rows_with(rows, "RESEARCHER")[..] else {
        panic!("expected one project row for Researcher");
    };
    let [researcher_agent] = rows_with(rows, "Researcher")[..] else {
        panic!("expected one agent row for Researcher");
    };
    let new_project = rows_with(rows, "New project")[0];
    LayoutRows {
        terminal_project,
        terminal_agent,
        researcher_project,
        researcher_agent,
        new_project,
    }
}

#[test]
fn test_default_layout_shows_agents_column() {
    let (_app, rows) = drawn_layout();
    let screen = rows.join("\n");
    assert!(!screen.contains("┌ AGENTS"));
    assert!(screen.contains("CHAT"));
    assert!(screen.contains("KERNEL"));
    // The agents panel's lists are sections under its HOME title.
    assert!(rows.iter().any(|r| r.contains("▾  PROJECTS")));
    assert!(rows.iter().any(|r| r.contains("▸  AGENTS")));
    assert!(!screen.contains("←→"));
    let _ = layout_rows(&rows);
    assert!(!screen.contains("12│"));
    let above_footer = rows[..rows.len() - 1].join("\n");
    assert!(!above_footer.contains("# ") && !above_footer.contains("@ "));
    assert!(!screen.contains('↳'));
    // A ▸ marks only the folded section headings.
    assert!(rows
        .iter()
        .filter(|r| r.contains('▸'))
        .all(|r| r.contains("▸  ") && r.contains(|c: char| c.is_ascii_uppercase())));
    assert!(!screen.contains("space fold") && !screen.contains("^N new"));
    assert!(!screen.contains("Reviews"));
}

#[test]
fn test_default_layout_project_rows_show_their_agents() {
    let (_app, rows) = drawn_layout();
    let r = layout_rows(&rows);
    assert!(rows[r.terminal_project].contains("🗁  TERMINAL AGENT"));
    // An idle agent leaves the icon column blank, even when it is active.
    let agent_panel: String = rows[r.terminal_agent].chars().take(30).collect();
    assert!(
        !agent_panel.contains('●') && !agent_panel.contains('·'),
        "{agent_panel:?}"
    );
    assert_eq!(
        char_column(&rows[r.terminal_agent], "Terminal Agent"),
        char_column(&rows[r.terminal_project], "TERMINAL AGENT")
    );
    assert!(rows[r.terminal_agent].contains(" 3m "));
    assert!(rows[r.researcher_project].contains("🗁  RESEARCHER"));
    // Only Researcher has a spawn, and it is thinking: its ring stands in
    // for the open marker.
    assert_eq!(rows_with(&rows, "▾"), rows_with(&rows, "▾  PROJECTS"));
    assert!(!rows[r.researcher_agent].contains('▾'));

    // A thinking agent shows the chat's braille spinner in the icon column.
    let ring_col = char_column(&rows[r.terminal_project], "🗁");
    let ring: String = rows[r.researcher_agent]
        .chars()
        .skip(ring_col)
        .take(crate::animation::AURA_WIDTH)
        .collect();
    assert!(
        is_aura_ring(&ring),
        "expected the braille spinner, got {ring:?}"
    );
}

#[test]
fn test_default_layout_lines_up_icons_and_names() {
    let (_app, rows) = drawn_layout();
    let r = layout_rows(&rows);
    let ring_col = char_column(&rows[r.terminal_project], "🗁");
    // Icons and names line up down the list, projects stacked with no
    // blank row between them.
    assert_eq!(
        char_column(&rows[r.terminal_project], "🗁"),
        char_column(&rows[r.new_project], "+")
    );
    assert_eq!(ring_col, char_column(&rows[r.terminal_project], "🗁"));
    assert_eq!(
        char_column(&rows[r.new_project], "New project"),
        char_column(&rows[r.researcher_project], "RESEARCHER")
    );
    // Projects and agents are one line each, and the next project's
    // header comes right after the previous project's last row.
    assert_eq!(r.terminal_agent, r.terminal_project + 1);
    assert_eq!(r.researcher_project, r.terminal_agent + 1);
    assert_eq!(r.researcher_agent, r.researcher_project + 1);
}

#[test]
fn test_default_layout_puts_new_project_on_the_panels_last_row() {
    let (_app, rows) = drawn_layout();
    let new_project = layout_rows(&rows).new_project;
    // "+ New project" takes the open section's bottom row, right above
    // the headings of the sections after it.
    assert!(
        rows[new_project + 1].contains("▸  AGENTS"),
        "New project should sit on the panel's last row: {:?}",
        &rows[new_project..=new_project + 1]
    );
    assert!(new_project > rows_with(&rows, "reviewer #1")[0] + 1);
}

#[test]
fn test_default_layout_draws_spawns_under_their_parent() {
    let (_app, rows) = drawn_layout();
    let researcher_agent = layout_rows(&rows).researcher_agent;
    // Spawned agents sit further in than the project's first agent.
    assert!(
        char_column(&rows[rows_with(&rows, "reviewer #1")[0]], "reviewer #1")
            > char_column(&rows[researcher_agent], "Researcher")
    );
    // The spawn's tree line drops from under its parent's name and runs
    // through the empty icon column into the spawn's name.
    let reviewer = &rows[rows_with(&rows, "reviewer #1")[0]];
    let elbow = char_column(reviewer, "└──");
    assert_eq!(elbow, char_column(&rows[researcher_agent], "Researcher"));
    assert_eq!(
        char_column(reviewer, "reviewer #1"),
        elbow + 4,
        "{reviewer:?}"
    );
}

/// The default layout with the agents panel's roster tab open, drawn
/// 120 wide.
fn roster_tab() -> (crate::App, Vec<String>) {
    use crate::app::{AgentsTab, PaneTab};
    let (mut app, _rows) = drawn_layout();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    let rows = render_rows(&mut app, 120);
    (app, rows)
}

#[test]
fn test_default_layout_agents_panel_shows_no_cursor_arrow() {
    let (mut app, _rows) = drawn_layout();
    // Neither the lit row nor any other shows a cursor arrow.
    let rows = render_rows(&mut app, 200);
    let panel: Vec<String> = rows.iter().map(|r| r.chars().take(30).collect()).collect();
    assert!(
        panel.iter().all(|r| !r.contains('>')),
        "projects list should not show a cursor arrow: {panel:#?}"
    );
}

#[test]
fn test_default_layout_roster_tab_lists_definitions_and_new_agent() {
    let (_app, rows) = roster_tab();
    let screen = rows.join("\n");
    assert!(screen.contains("@  reviewer"));
    assert!(!screen.contains("Reviews"));
    assert!(screen.contains("+  New agent"));
    let column_of = |needle: &str| {
        rows.iter()
            .find_map(|r| r.find(needle).map(|i| r[..i].chars().count()))
            .unwrap()
    };
    assert_eq!(column_of("@"), column_of("+"));
    assert_eq!(column_of("reviewer"), column_of("New agent"));
    assert!(!screen.contains("spawn") && !screen.contains(" del"));
    assert!(!screen.contains("Researcher"));
    // "+ New agent" takes the open section's bottom row, like "+ New
    // project", above the next section's heading.
    let new_agent = rows.iter().position(|r| r.contains("New agent")).unwrap();
    assert!(
        rows[new_agent + 1].contains("▸  WORKFLOWS"),
        "New agent should sit on the panel's last row: {:?}",
        &rows[new_agent..=new_agent + 1]
    );
    assert!(new_agent > rows.iter().position(|r| r.contains("@  reviewer")).unwrap() + 1);
}

#[test]
fn test_default_layout_roster_at_sign_is_gray_and_name_white() {
    let (mut app, _rows) = roster_tab();
    // The roster `@` is gray; the agent name stays white.
    let buffer = render_buffer(&mut app, 120);
    let theme = test_theme();
    let reviewer_row = row_of(&buffer, "reviewer");
    let (_, at) = find_cell(&buffer, reviewer_row, "@").unwrap();
    let (_, name) = find_cell(&buffer, reviewer_row, "reviewer").unwrap();
    assert_eq!(at.fg, Some(theme.colors.muted));
    assert_eq!(name.fg, Some(theme.colors.list_primary));
}

/// An app showing the roster of `definitions`, each a name and its
/// abbreviation.
fn roster_app(definitions: &[(&str, Option<&str>)]) -> crate::App {
    use crate::app::{AgentsTab, PaneTab};
    use crate::events::{AgentDefinitionSummary, UiCommand};
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgentDefinitions(
        definitions
            .iter()
            .map(|&(name, abbreviation)| AgentDefinitionSummary {
                name: name.to_string(),
                description: format!("What {name} does"),
                abbreviation: abbreviation.map(str::to_string),
            })
            .collect(),
    ));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    app
}

/// Every roster row `width` columns wide, then "+ New agent".
fn roster_lines(
    app: &crate::App,
    width: u16,
    theme: &crate::Theme,
) -> Vec<ratatui::text::Line<'static>> {
    let list = super::super::agents::roster::roster_list(app, (0, usize::MAX), theme);
    let mut lines = list.lines(width, theme);
    lines.extend(list.pinned_line(width, theme));
    lines
}

/// The text of each of `lines`.
fn line_texts(lines: &[ratatui::text::Line<'_>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect()
}

#[test]
fn roster_rows_end_in_their_abbreviation_lined_up_at_the_far_right() {
    let mut app = roster_app(&[
        ("rust-engineer", Some("REN")),
        ("reviewer", Some("REV")),
        ("explorer", Some("EXP")),
    ]);
    let rows = render_rows(&mut app, 120);
    // The panel's text from just after the name to its right border.
    let end_of = |name: &str| -> String {
        let row = &rows[line_with(&rows, &format!("@  {name}"))];
        let after = &row[row.find(name).unwrap() + name.len()..];
        after[..after.find('│').expect("border")].to_string()
    };
    for (name, abbreviation) in [
        ("rust-engineer", "REN"),
        ("reviewer", "REV"),
        ("explorer", "EXP"),
    ] {
        let end = end_of(name);
        assert!(
            end.ends_with(&format!(" {abbreviation} ")),
            "{name}: {end:?}"
        );
        assert!(
            end.trim_start().starts_with(abbreviation.trim_end()),
            "{end:?}"
        );
    }
    let column = |name: &str| {
        let row = &rows[line_with(&rows, &format!("@  {name}"))];
        char_column(row, name) + name.len() + end_of(name).len() - 4
    };
    assert_eq!(column("rust-engineer"), column("reviewer"));
    assert_eq!(column("reviewer"), column("explorer"));

    // "+ New agent" has none.
    let new_agent = &rows[line_with(&rows, "+  New agent")];
    let after = &new_agent[new_agent.find("New agent").unwrap() + "New agent".len()..];
    let after = &after[..after.find('│').expect("border")];
    assert!(after.chars().all(|c| c == ' '), "{new_agent:?}");
}

#[test]
fn a_roster_abbreviation_is_in_the_time_color_on_its_row_fill_lit_or_not() {
    let mut app = roster_app(&[
        ("rust-engineer", Some("REN")),
        ("reviewer", Some("REV")),
        ("explorer", Some("EXP")),
    ]);
    let theme = test_theme();
    let buffer = render_buffer(&mut app, 120);
    // Its row in the list: the chat names it too.
    let lit = row_of(&buffer, "@  rust-engineer");
    let (name_at, _) = find_cell(&buffer, lit, "rust-engineer").unwrap();
    mouse_at(
        &mut app,
        crossterm::event::MouseEventKind::Moved,
        (name_at, lit),
    );
    let buffer = render_buffer(&mut app, 120);
    let (_, at) = find_cell(&buffer, lit, "@").unwrap();
    assert_eq!(
        at.bg,
        Some(theme.colors.surface_hover),
        "lit under the pointer"
    );
    for (name, abbreviation) in [("rust-engineer", "REN"), ("explorer", "EXP")] {
        let line = row_of(&buffer, &format!("@  {name}"));
        let (_, cell) = find_cell(&buffer, line, &format!("{abbreviation} ")).unwrap();
        let (_, at) = find_cell(&buffer, line, "@").unwrap();
        assert_eq!(cell.bg, at.bg, "{name}");
        assert_eq!(cell.fg, Some(theme.colors.muted), "{name}");
    }
}

#[test]
fn a_narrow_roster_cuts_the_name_then_drops_the_abbreviation() {
    use crate::animation::AURA_WIDTH;
    let app = roster_app(&[("rust-engineer", Some("REN")), ("reviewer", Some("REV"))]);
    let theme = test_theme();
    // ` `, the icon column and its pad, then ` REV `.
    let around = 1 + AURA_WIDTH + 1 + 5;
    for width in around..=around + 20 {
        let lines = roster_lines(&app, u16::try_from(width).unwrap(), &theme);
        let texts = line_texts(&lines);
        for (line, text) in lines.iter().zip(&texts) {
            assert_eq!(line.width(), width, "width {width}: {text:?}");
        }
        let [engineer, reviewer, new_agent] = &texts[..] else {
            panic!("{texts:?}");
        };
        if width >= around + 4 {
            assert!(engineer.ends_with(" REN "), "{engineer:?}");
            assert!(reviewer.ends_with(" REV "), "{reviewer:?}");
            assert!(
                engineer.contains("rust-engineer") || engineer.contains('…'),
                "the name is cut first: {engineer:?}"
            );
        } else {
            assert!(!engineer.contains("RE"), "{engineer:?}");
            assert!(!reviewer.contains("REV"), "{reviewer:?}");
        }
        let lead = " ".repeat(AURA_WIDTH);
        assert!(new_agent.starts_with(&format!(" +{lead}")), "{new_agent:?}");
        assert!(!new_agent.contains("RE"), "{new_agent:?}");
    }

    // Roster rows without an abbreviation keep the plain layout.
    let plain = roster_app(&[("reviewer", None)]);
    let texts = line_texts(&roster_lines(&plain, 24, &theme));
    let lead = " ".repeat(AURA_WIDTH);
    let name_width = 24 - 2 - AURA_WIDTH;
    assert_eq!(texts[0], format!(" @{lead}{:<name_width$}", "reviewer"));
    assert_eq!(texts[1], format!(" +{lead}{:<name_width$}", "New agent"));
}

#[test]
fn test_format_ago_steps_up_at_each_unit() {
    use crate::components::format_ago;
    const MIN: u64 = 60_000;
    let now = 100 * 7 * 24 * 60 * MIN;
    let ago = |ms: u64| format_ago(now - ms, now);
    assert_eq!(ago(0), "now");
    assert_eq!(ago(MIN - 1), "now");
    assert_eq!(ago(MIN), "1m");
    assert_eq!(ago(60 * MIN - 1), "59m");
    assert_eq!(ago(60 * MIN), "1h");
    assert_eq!(ago(24 * 60 * MIN), "1d");
    assert_eq!(ago(7 * 24 * 60 * MIN - 1), "6d");
    assert_eq!(ago(7 * 24 * 60 * MIN), "1w");
    assert_eq!(format_ago(now + MIN, now), "now");
}
