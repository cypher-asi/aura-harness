use super::*;
use crate::components::ButtonSpot;
use crate::host::{HostAction, HostFact, HostRow, HostSection};
use ratatui::style::Modifier;

fn text(lines: &[Line<'_>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
        .collect()
}

fn host_lines(view: &HostView, project: bool, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    host_info(view, project, (width, None), theme)
        .0
        .into_lines()
}

/// The HOST buttons on their own, `width` columns wide, and where each
/// is.
fn button_lines(
    actions: &[HostAction],
    hovered: Option<usize>,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<ButtonSpot>) {
    let mut info = Info::new(width, theme).list_headings();
    let spots = info.buttons(&buttons(actions, hovered));
    (info.into_lines(), spots)
}

fn view() -> HostView {
    HostView {
        agent_id: "aa".into(),
        placement: PlacementView::Cloud,
        title: "boxd · aura-re36-3f9c".into(),
        status: "● ready".into(),
        sections: vec![HostSection {
            title: "RESOURCES".into(),
            facts: vec![
                HostFact::new("Memory", "6.0 GiB of 16.0 GiB").with_percent(37.5),
                HostFact::new("Disk", "91 GiB of 100 GiB").with_percent(91.0),
            ],
        }],
        actions: vec![HostAction::Pull, HostAction::Sleep],
        project: vec![HostRow {
            agent_id: "aa".into(),
            agent: "RE36".into(),
            host: "aura-re36-3f9c".into(),
            state: "ready".into(),
            per_hour: "€0.05/h".into(),
            total: "€0.12".into(),
            owner: Some("Alice".into()),
        }],
        runners: Vec::new(),
        project_total: Some("1 cloud machine".into()),
        as_of: None,
        links: Vec::new(),
        links_note: None,
    }
}

#[test]
fn the_runner_row_shows_each_state_and_its_costs() {
    use crate::host::RunnerRow;
    let theme = Theme::cyber();
    for state in [
        "starting",
        "landing",
        "idle",
        "hibernated",
        "unreachable: merges wait",
        "can't start: merges wait",
        "fallback: the hub lands",
        "stopped: the hub lands",
    ] {
        let mut view = view();
        view.runners = vec![RunnerRow {
            code: "MRU1".into(),
            repo: "cypher-asi/aura-harness".into(),
            machine: "aura-queue-1a2b3c4d".into(),
            size: "16x64".into(),
            state: state.into(),
            build: String::new(),
            per_hour: "€0.94/h".into(),
            today: "€2.10 today".into(),
        }];
        view.actions.push(HostAction::StopRunner);
        let shown = text(&host_lines(&view, false, 140, &theme)).join("\n");
        assert!(shown.contains("MERGE QUEUE RUNNER"), "{shown}");
        // Named as its merge-runner instance is in AGENTS.
        assert!(shown.contains("MRU1 cypher-asi/aura-harness"), "{shown}");
        let detail = format!("aura-queue-1a2b3c4d · 16x64 · {state} · €0.94/h · €2.10 today");
        assert!(shown.contains(&detail), "{state}: {shown}");
        let (buttons, _) = button_lines(&view.actions, None, 140, &theme);
        let buttons = text(&buttons).join("\n");
        assert!(buttons.contains(" stop queue runner "), "{buttons}");
    }
    assert!(!text(&host_lines(&view(), false, 140, &theme))
        .join("\n")
        .contains("MERGE QUEUE RUNNER"));
}

#[test]
fn the_runner_row_shows_its_build_after_its_state() {
    use crate::host::RunnerRow;
    let theme = Theme::cyber();
    for build in [
        "build 0cc721d3a1e4",
        "build 0cc721d3a1e4, not this app's 2e0123be9d98",
        "build unknown",
    ] {
        let mut view = view();
        view.runners = vec![RunnerRow {
            code: String::new(),
            repo: "cypher-asi/aura-harness".into(),
            machine: "aura-queue-8ca31cee".into(),
            size: "16x64".into(),
            state: "idle".into(),
            build: build.into(),
            per_hour: "€0.94/h".into(),
            today: "€2.10 today".into(),
        }];
        let shown = text(&host_lines(&view, false, 200, &theme)).join("\n");
        let detail =
            format!("aura-queue-8ca31cee · 16x64 · idle · {build} · €0.94/h · €2.10 today");
        assert!(shown.contains(&detail), "{build}: {shown}");
    }
}

#[test]
fn a_near_full_use_and_its_bar_take_the_accent() {
    let theme = Theme::cyber();
    let lines = host_lines(&view(), false, 80, &theme);
    let title = &lines[0].spans[0];
    assert_eq!(title.style.fg, Some(theme.colors.list_primary));
    assert!(!title.style.add_modifier.contains(Modifier::BOLD));
    let disk = lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.contains("Disk")))
        .expect("the disk fact");
    let fg = |content: &str| {
        disk.spans
            .iter()
            .find(|span| span.content.as_ref() == content)
            .and_then(|span| span.style.fg)
    };
    assert_eq!(fg("██████████"), Some(theme.colors.success));
    assert_eq!(fg("91 GiB of 100 GiB"), Some(theme.colors.success));
}

/// The whole screen `app` draws at 160×40, a line per row.
fn screen(app: &mut App) -> String {
    use ratatui::{backend::TestBackend, Terminal};

    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_long_view_scrolls_inside_a_scrollbar() {
    use crate::events::{AgentSummary, UiCommand};
    use crate::{PaneTab, SidePanelTab};

    let mut app = App::new();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "aa".into(),
        name: "Lead".into(),
        ..AgentSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("aa".into()));
    let mut long = view();
    long.sections = (0..12)
        .map(|n| HostSection {
            title: format!("SECTION {n}"),
            facts: vec![HostFact::new("Region", "fra")],
        })
        .collect();
    app.process_command(UiCommand::SetHost(Box::new(long)));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::Host));
    let all = screen(&mut app);
    assert!(all.contains("boxd · aura-re36-3f9c"), "{all}");
    assert!(
        !all.contains("⇧←→ tabs"),
        "no tab spells out its keys: {all}"
    );
    assert!(all.contains('┃'), "the scrollbar's thumb: {all}");
    assert!(!all.contains(" pull changes "), "the buttons are below");

    let side = app.areas.sandbox.expect("the side panel");
    for _ in 0..40 {
        app.handle_mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: side.x + 2,
            row: side.y + 3,
            modifiers: crossterm::event::KeyModifiers::NONE,
        });
    }
    let all = screen(&mut app);
    assert!(all.contains(" pull changes "), "{all}");
    assert!(!all.contains("boxd · aura-re36-3f9c"), "{all}");
}

#[test]
fn a_view_lists_its_sections_bars_and_buttons() {
    let view = view();
    let lines = text(&host_lines(&view, false, 80, &Theme::default()));
    assert_eq!(lines[0], "boxd · aura-re36-3f9c");
    assert!(lines.iter().any(|l| l == "  RESOURCES"), "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Memory    ████░░░░░░ 6.0 GiB of 16.0 GiB")),
        "{lines:?}"
    );
    let theme = Theme::default();
    let (buttons, spots) = button_lines(&view.actions, None, 80, &theme);
    assert_eq!(text(&buttons), ["  pull changes   sleep "]);
    assert_eq!(spots, [(0, 1, 14), (0, 16, 7)]);
    let (buttons, spots) = button_lines(&view.actions, None, 20, &theme);
    assert_eq!(
        text(&buttons),
        ["  pull changes ", "  sleep "],
        "a button that does not fit goes on the next line"
    );
    assert_eq!(spots, [(0, 1, 14), (1, 1, 7)]);
    assert!(
        !lines.iter().any(|l| l == "  PROJECT"),
        "project rows only in project scope"
    );
    let project = text(&host_lines(&view, true, 80, &Theme::default()));
    assert!(
        project
            .iter()
            .any(|l| l.contains("RE36  aura-re36-3f9c · ready · €0.05/h · €0.12 · Alice")),
        "{project:?}"
    );
}

#[test]
fn sections_are_list_headings_with_no_blank_row_between_them() {
    let theme = Theme::cyber();
    let mut view = view();
    view.sections.push(HostSection {
        title: "Cost".into(),
        facts: vec![HostFact::new("Now", "€0.05/h")],
    });
    let lines = host_lines(&view, true, 80, &theme);
    let rows = text(&lines);
    let at = |title: &str| rows.iter().position(|row| row == title);
    let (Some(project), Some(resources), Some(cost)) =
        (at("  PROJECT"), at("  RESOURCES"), at("  COST"))
    else {
        panic!("every section is headed in capitals: {rows:?}");
    };
    for heading in [project, resources, cost] {
        let label = &lines[heading].spans[1];
        assert_eq!(label.style, crate::design::heading_text(&theme));
        assert!(
            !rows[heading - 1].is_empty(),
            "no blank row above: {rows:?}"
        );
        assert!(!rows[heading + 1].is_empty(), "none under: {rows:?}");
    }
    assert!(rows[resources + 1].starts_with("  Memory"), "{rows:?}");
}
