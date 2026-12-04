//! The single-line lists of the side and Kernel panels, CHANNELS, AGENTS,
//! ARCHIVE, INTEGRATIONS, KERNEL, FILES and PROCESSES, paint from their
//! views exactly as from the grid: as they come, under the pointer, under
//! an open menu, dragged, shown over the chat, scrolled and with nothing
//! to list.

use super::fixtures::{agent, seed, session};
use super::panels::{list_of, on_row, same_both_ways};
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    AgentDefinitionSummary, AgentSummary, ChannelSummary, IntegrationState, IntegrationView,
    ProcessKind, ProcessStatus, ProcessSummary, RecordStatus, RecordSummary, UiCommand,
    VaultEntryState, VaultEntryView, VaultView,
};
use aura_ui_terminal::components::CellState;
use aura_ui_terminal::view::ListRow;
use aura_ui_terminal::{AgentsTab, PaneTab, RecordsTab, SidePanelTab};
use winit::event::{MouseButton, MouseScrollDelta};

const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);
const AGENTS: PaneTab = PaneTab::Agents(AgentsTab::Roster);
const ARCHIVE: PaneTab = PaneTab::Agents(AgentsTab::Archive);
const INTEGRATIONS: PaneTab = PaneTab::Agents(AgentsTab::Integrations);
const KERNEL: PaneTab = PaneTab::Records(RecordsTab::Kernel);
const FILES: PaneTab = PaneTab::Side(SidePanelTab::Files);
const PROCESSES: PaneTab = PaneTab::Side(SidePanelTab::Processes);

const HOUR_MS: u64 = 3_600_000;

fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default()
}

fn open(h: &mut Stage, tab: PaneTab) {
    h.shell.tabs.front_mut().tui.select_pane_tab(tab);
    h.shell.frame(h.now);
}

/// The states the items of the list `tab` shows are drawn in.
fn states(h: &Stage, tab: PaneTab) -> Vec<CellState> {
    let list = list_of(h, tab);
    let items = list.rows.iter().filter_map(ListRow::item);
    items.map(|item| item.state).collect()
}

/// The row of the list `tab` shows that holds the item `name`.
fn row_named(h: &Stage, tab: PaneTab, name: &str) -> u16 {
    let row = list_of(h, tab)
        .rows
        .iter()
        .position(|row| row.item().is_some_and(|item| item.name == name));
    u16::try_from(row.unwrap_or_else(|| panic!("no {name}"))).unwrap_or(u16::MAX)
}

fn hover(h: &mut Stage, tab: PaneTab, k: u16) {
    h.shell.pointer_moved(on_row(h, tab, k));
    h.shell.frame(h.now);
}

fn click(h: &mut Stage, button: MouseButton) {
    h.shell.button(button, true, h.now);
    h.shell.button(button, false, h.now);
    h.shell.frame(h.now);
}

fn wheel(h: &mut Stage, notches: usize, lines: f32) {
    for _ in 0..notches {
        h.shell
            .wheel(MouseScrollDelta::LineDelta(0.0, lines), h.now);
        h.shell.frame(h.now);
    }
}

fn wheel_down(h: &mut Stage, notches: usize) {
    wheel(h, notches, -1.0);
}

fn wheel_up(h: &mut Stage, notches: usize) {
    wheel(h, notches, 1.0);
}

fn channel(n: usize) -> ChannelSummary {
    ChannelSummary {
        id: format!("c{n}"),
        slug: format!("channel-{n:02}"),
        coordinator_id: format!("k{n}"),
        ..ChannelSummary::default()
    }
}

#[test]
fn channels_paint_from_their_view_hovered_dragged_and_scrolled() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetChannels((0..30).map(channel).collect())]);
    open(&mut h, CHANNELS);
    same_both_ways("lists-channels", &mut h);

    hover(&mut h, CHANNELS, 1);
    assert_eq!(states(&h, CHANNELS)[1], CellState::Hovered);
    same_both_ways("lists-channels-hovered", &mut h);

    // Pressed and taken two rows down, the channel goes there.
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.pointer_moved(on_row(&h, CHANNELS, 3));
    h.shell.frame(h.now);
    assert!(list_of(&h, CHANNELS).drop.is_some(), "it is dragged");
    same_both_ways("lists-channels-dragged", &mut h);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);

    wheel_down(&mut h, 4);
    assert_ne!(list_of(&h, CHANNELS).first, 0, "the wheel scrolled it");
    same_both_ways("lists-channels-scrolled", &mut h);
}

#[test]
fn the_roster_paints_its_codes_from_its_view_under_its_menu() {
    let mut h = stage();
    seed(&mut h);
    let definition = |name: &str, abbreviation: Option<&str>| AgentDefinitionSummary {
        name: name.into(),
        description: format!("What {name} does"),
        abbreviation: abbreviation.map(Into::into),
        programmed: None,
    };
    h.apply([UiCommand::SetAgentDefinitions(vec![
        definition("reviewer", Some("REV")),
        definition("rust-engineer", Some("REN")),
        definition("explorer", None),
    ])]);
    open(&mut h, AGENTS);
    same_both_ways("lists-agents", &mut h);

    hover(&mut h, AGENTS, 2);
    assert_eq!(states(&h, AGENTS)[2], CellState::Hovered);
    same_both_ways("lists-agents-hovered", &mut h);

    hover(&mut h, AGENTS, 0);
    click(&mut h, MouseButton::Right);
    assert_eq!(states(&h, AGENTS)[0], CellState::Hovered, "lit by its menu");
    same_both_ways("lists-agents-menu", &mut h);
}

fn archived(id: &str, name: &str, depth: usize, hours_ago: u64) -> AgentSummary {
    let now = now_ms();
    AgentSummary {
        archived_at_ms: Some(now - hours_ago * HOUR_MS),
        last_active_ms: Some(now - (hours_ago + 2) * HOUR_MS),
        ..agent(id, name, depth, None)
    }
}

#[test]
fn the_archive_paints_its_days_and_trees_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetArchivedAgents(vec![
        archived("x1", "Agent07", 0, 0),
        archived("x2", "reviewer #1", 1, 0),
        archived("x3", "reviewer #2", 1, 0),
        archived("x4", "Agent05", 0, 30),
        archived("x5", "Agent02", 0, 100),
    ])]);
    open(&mut h, ARCHIVE);
    let rows = list_of(&h, ARCHIVE).rows;
    assert!(
        matches!(rows.first(), Some(ListRow::Heading(_))),
        "{rows:?}"
    );
    same_both_ways("lists-archive", &mut h);

    // Agent07's ▸, in the icon column, opens it over the agents under it.
    let mut fold = on_row(&h, ARCHIVE, 1);
    fold.x -= 6.5 * h.shell.metrics.cell.width;
    h.shell.pointer_moved(fold);
    click(&mut h, MouseButton::Left);
    let rows = list_of(&h, ARCHIVE).rows;
    let guided = rows.iter().filter_map(ListRow::item);
    assert!(
        guided
            .filter(|item| item.guides.as_ref().is_some_and(|g| !g.is_empty()))
            .count()
            == 2,
        "{rows:?}"
    );
    same_both_ways("lists-archive-open", &mut h);

    hover(&mut h, ARCHIVE, 3);
    same_both_ways("lists-archive-hovered", &mut h);
}

#[test]
fn a_click_on_an_archive_day_folds_it_in_the_window() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetArchivedAgents(vec![
        archived("x1", "Agent07", 0, 0),
        archived("x4", "Agent02", 0, 100),
    ])]);
    open(&mut h, ARCHIVE);
    let heading = |h: &Stage| match list_of(h, ARCHIVE).rows.first() {
        Some(ListRow::Heading(heading)) => heading.fold,
        _ => None,
    };
    assert_eq!(heading(&h), Some(true), "a foldable day, open");
    same_both_ways("lists-archive-days", &mut h);

    hover(&mut h, ARCHIVE, 0);
    click(&mut h, MouseButton::Left);
    assert_eq!(heading(&h), Some(false), "its chevron turns");
    let names: Vec<String> = (list_of(&h, ARCHIVE).rows.iter())
        .filter_map(ListRow::item)
        .map(|item| item.name.clone())
        .collect();
    assert_eq!(
        names,
        ["Agent02"],
        "today's agent folds away, the other day stays"
    );
    same_both_ways("lists-archive-day-folded", &mut h);
}

#[test]
fn integrations_paint_their_dots_from_their_view_under_a_menu() {
    let mut h = stage();
    seed(&mut h);
    let integration = |id: &str, name: &str, state| IntegrationView {
        id: id.into(),
        name: name.into(),
        state,
        ..IntegrationView::default()
    };
    h.apply([UiCommand::SetIntegrations(vec![
        integration("github", "GitHub", IntegrationState::Connected),
        integration("boxd", "boxd", IntegrationState::NotConnected),
        integration("runpod", "Runpod", IntegrationState::Failed),
        integration("linear", "Linear", IntegrationState::Busy),
    ])]);
    open(&mut h, INTEGRATIONS);
    same_both_ways("lists-integrations", &mut h);

    hover(&mut h, INTEGRATIONS, 1);
    click(&mut h, MouseButton::Right);
    same_both_ways("lists-integrations-menu", &mut h);
}

#[test]
fn the_vault_paints_its_entries_in_the_integrations_place_under_a_menu() {
    let mut h = stage();
    seed(&mut h);
    let entry = |name: &str, state| VaultEntryView {
        name: name.into(),
        state,
        fingerprint: "3f9a0c12".into(),
        version: 1,
        ..VaultEntryView::default()
    };
    h.apply([UiCommand::SetIntegrations(Vec::new())]);
    open(&mut h, INTEGRATIONS);
    h.shell.tabs.front_mut().tui.open_vault();
    let view = VaultView {
        persistent: true,
        entries: vec![
            entry("integration.render-network", VaultEntryState::Ok),
            entry("otoy.login", VaultEntryState::Expiring),
            entry("notes.pin", VaultEntryState::Unused),
        ],
        ..VaultView::default()
    };
    h.apply([UiCommand::SetVault(Box::new(view))]);
    h.shell.frame(h.now);
    let names: Vec<String> = list_of(&h, INTEGRATIONS)
        .rows
        .iter()
        .filter_map(ListRow::item)
        .map(|item| item.name.clone())
        .collect();
    assert_eq!(
        names,
        ["integration.render-network", "otoy.login", "notes.pin"]
    );
    same_both_ways("lists-vault", &mut h);

    let login = row_named(&h, INTEGRATIONS, "otoy.login");
    hover(&mut h, INTEGRATIONS, login);
    click(&mut h, MouseButton::Right);
    same_both_ways("lists-vault-menu", &mut h);
}

#[test]
fn the_files_tab_paints_its_tree_from_its_view_opened_and_shown() {
    let mut h = stage();
    session(&mut h);
    h.apply([UiCommand::SetSandboxRoot(env!("CARGO_MANIFEST_DIR").into())]);
    open(&mut h, FILES);
    same_both_ways("lists-files", &mut h);

    let (manifest, src) = (
        row_named(&h, FILES, "Cargo.toml"),
        row_named(&h, FILES, "src"),
    );
    hover(&mut h, FILES, manifest);
    click(&mut h, MouseButton::Left);
    hover(&mut h, FILES, src);
    let shown = states(&h, FILES)[usize::from(manifest)];
    assert_eq!(shown, CellState::Selected, "the file is over the chat");
    same_both_ways("lists-files-shown", &mut h);

    // Opened, `src` lists what is in it under it, its chevron turning.
    click(&mut h, MouseButton::Left);
    let rows = list_of(&h, FILES).rows;
    let under = rows.get(usize::from(src) + 1).and_then(ListRow::item);
    assert_eq!(under.map(|item| item.depth), Some(1), "src opened");
    same_both_ways("lists-files-open", &mut h);
}

fn process(n: usize, now: u64) -> ProcessSummary {
    let kinds = [ProcessKind::Command, ProcessKind::Agent, ProcessKind::Task];
    let statuses = [
        ProcessStatus::Exited,
        ProcessStatus::Failed,
        ProcessStatus::Killed,
        ProcessStatus::Idle,
    ];
    let elapsed = u64::try_from(n).unwrap_or_default() * 7_000;
    ProcessSummary {
        id: format!("p{n}"),
        kind: kinds[n % kinds.len()],
        label: format!("cargo test -p crate-{n:02}"),
        status: statuses[n % statuses.len()],
        owner_agent_id: "a1".into(),
        owner_name: "Agent01".into(),
        depth: n % 2,
        started_ms: now - 600_000,
        ended_ms: Some(now - 600_000 + elapsed),
        ..ProcessSummary::default()
    }
}

#[test]
fn processes_paint_from_their_view_as_they_scroll() {
    let mut h = stage();
    session(&mut h);
    let now = now_ms();
    h.apply([UiCommand::SetProcesses(
        (0..40).map(|n| process(n, now)).collect(),
    )]);
    open(&mut h, PROCESSES);
    same_both_ways("lists-processes", &mut h);

    hover(&mut h, PROCESSES, 2);
    assert_eq!(states(&h, PROCESSES)[2], CellState::Hovered);
    same_both_ways("lists-processes-hovered", &mut h);

    wheel_down(&mut h, 3);
    assert_ne!(list_of(&h, PROCESSES).first, 0, "the wheel scrolled it");
    same_both_ways("lists-processes-scrolled", &mut h);
}

fn record(seq: u64) -> RecordSummary {
    let n = usize::try_from(seq).unwrap_or_default();
    let kinds = ["Prompt", "LLM", "ToolCall", "ToolRes", "Reply", "Policy"];
    let statuses = [
        RecordStatus::Ok,
        RecordStatus::Error,
        RecordStatus::Pending,
        RecordStatus::None,
    ];
    let kind = kinds[n % kinds.len()];
    let tool = matches!(kind, "ToolCall" | "ToolRes");
    let column = |text: &str| if tool { text.into() } else { String::new() };
    RecordSummary {
        seq,
        timestamp: String::new(),
        full_hash: format!("{seq:064x}"),
        hash_suffix: String::new(),
        tx_kind: kind.into(),
        sender: String::new(),
        message: String::new(),
        action_count: 0,
        effect_status: String::new(),
        status: statuses[n % statuses.len()],
        info: format!("step {seq} of the turn"),
        what: column(if n % 4 == 3 { "failed" } else { "read_file" }),
        group: column("fs"),
        detail: column("src/lib.rs and what it found there"),
        error_details: String::new(),
        tx_id: String::new(),
        agent_id: String::new(),
        ts_ms: 0,
        policy: None,
    }
}

/// The states KERNEL's records are drawn in.
fn record_states(h: &Stage) -> Vec<CellState> {
    let list = list_of(h, KERNEL);
    let records = list.rows.iter().filter_map(|row| match row {
        ListRow::Record(record) => Some(record.state),
        _ => None,
    });
    records.collect()
}

#[test]
fn kernel_paints_its_records_from_its_view_hovered_shown_and_scrolled() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetRecords((1..=60).map(record).collect())]);
    open(&mut h, KERNEL);
    same_both_ways("lists-kernel", &mut h);

    hover(&mut h, KERNEL, 2);
    assert_eq!(record_states(&h)[2], CellState::Hovered);
    same_both_ways("lists-kernel-hovered", &mut h);

    click(&mut h, MouseButton::Left);
    let shown = record_states(&h)[2];
    assert_eq!(shown, CellState::Selected, "the record is over the chat");
    same_both_ways("lists-kernel-shown", &mut h);

    let newest = list_of(&h, KERNEL).first;
    wheel_up(&mut h, 3);
    let first = list_of(&h, KERNEL).first;
    assert!(first < newest, "the wheel scrolled it: {first} of {newest}");
    same_both_ways("lists-kernel-scrolled", &mut h);
}

#[test]
fn a_list_with_nothing_in_it_paints_what_it_says_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    for (name, tab) in [
        ("lists-channels-empty", CHANNELS),
        ("lists-archive-empty", ARCHIVE),
        ("lists-integrations-loading", INTEGRATIONS),
    ] {
        open(&mut h, tab);
        assert!(list_of(&h, tab).empty.is_some(), "{name}");
        same_both_ways(name, &mut h);
    }
}
