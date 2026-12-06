//! The agents panel on the design system (`docs/design-system.md`, "Left
//! panel"): every icon column holds an `IconView` Small in the icon gray,
//! every name and header label starts at `NAME_COLUMN`, a project's name
//! is a heading's gray with the small `+` button at its end, an agent's
//! archive action is the small button, and the bar's icon tabs are the
//! `IconView` Large box.

use super::*;
use crate::app::{AgentButton, AgentsTab, HoverTarget, PaneTab};
use crate::components::IconView;
use crate::design::{self, IconSize, NAME_COLUMN, ROW_INSET};
use crate::events::{AgentSummary, UiCommand, VaultAuditView, VaultView};
use crate::Icon;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;

/// Agents in project "website": `lead`, a spawn of it, then `solo`; and
/// the agent in the chat, in project "docs", so none of them is lit.
fn projects_app() -> crate::App {
    let agent = |id: &str, name: &str, depth, project: &str| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        depth,
        project: Some(project.to_string()),
        ..AgentSummary::default()
    };
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(vec![
        agent("lead", "Lead", 0, "website"),
        agent("sub", "Helper", 1, "website"),
        agent("solo", "Solo", 0, "website"),
        agent("other", "Writer", 0, "docs"),
    ]));
    app.process_command(UiCommand::SetActiveAgent("other".to_string()));
    app
}

fn show(app: &mut crate::App, tab: AgentsTab) -> Buffer {
    app.select_pane_tab(PaneTab::Agents(tab));
    app.settle_tab_swipes();
    render_buffer(app, 140)
}

/// The first column inside the agents panel on row `y`, left of `x`.
fn inner_left(buffer: &Buffer, y: u16, x: u16) -> u16 {
    let border = (0..x)
        .rev()
        .find(|&cx| buffer[(cx, y)].symbol() == "│")
        .unwrap_or_else(|| panic!("no border left of column {x} on row {y}"));
    border + 1
}

/// The panel's right border on row `y`, right of `x`.
fn right_border(buffer: &Buffer, y: u16, x: u16) -> u16 {
    (x..buffer.area.width)
        .find(|&cx| buffer[(cx, y)].symbol() == "│")
        .unwrap_or_else(|| panic!("no border right of column {x} on row {y}"))
}

fn column(at: usize) -> u16 {
    u16::try_from(at).unwrap()
}

/// The row reading `label` in the agents panel, the leftmost panel: its
/// label's column inside the panel, and the cell in its icon column.
fn row_named(buffer: &Buffer, label: &str) -> (u16, u16, u16) {
    let (y, x) = (0..buffer.area.height)
        .filter_map(|y| find_cell(buffer, y, label).map(|(x, _)| (y, x)))
        .min_by_key(|&(_, x)| x)
        .unwrap_or_else(|| panic!("{label:?} not on screen"));
    let inner = inner_left(buffer, y, x);
    (y, inner, x - inner)
}

/// Row `label` has `glyph` in its icon column in the icon gray, and its
/// label where every name starts.
fn assert_icon_row(buffer: &Buffer, label: &str, glyph: &str) {
    let theme = test_theme();
    let (y, inner, name) = row_named(buffer, label);
    assert_eq!(name, column(NAME_COLUMN), "{label}: the name column");
    let icon = &buffer[(inner + column(ROW_INSET), y)];
    assert_eq!(icon.symbol(), glyph, "{label}: the icon column");
    assert_eq!(
        icon.fg,
        design::icon_color(&theme),
        "{label}: the icon gray"
    );
}

#[test]
fn every_search_row_is_the_search_icon_in_the_icon_gray_then_its_placeholder() {
    let search = Icon::Search.fallback();
    for (tab, label) in [
        (AgentsTab::Channels, "Search channels"),
        (AgentsTab::Projects, "Search projects"),
        (AgentsTab::Roster, "Search agents"),
        (AgentsTab::Workflows, "Search workflows"),
        (AgentsTab::Bench, "Search benchmarks"),
        (AgentsTab::Archive, "Search archive"),
        (AgentsTab::Integrations, "Search integrations"),
    ] {
        let mut app = crate::App::new();
        assert_icon_row(&show(&mut app, tab), label, search);
    }
    let mut app = crate::App::new();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Integrations));
    app.open_vault();
    let vault = show(&mut app, AgentsTab::Integrations);
    assert_icon_row(&vault, "Search secrets", search);
}

#[test]
fn back_and_forward_marks_sit_in_the_icon_column_in_the_icon_gray() {
    let mut app = crate::App::new();
    let integrations = show(&mut app, AgentsTab::Integrations);
    assert_icon_row(&integrations, "Vault", Icon::Submenu.fallback());

    app.open_vault();
    app.process_command(UiCommand::SetVault(Box::new(VaultView {
        audit: Some(VaultAuditView::default()),
        ..VaultView::default()
    })));
    assert!(app.vault_shows_audit());
    let audit = show(&mut app, AgentsTab::Integrations);
    assert_icon_row(&audit, "Vault", "‹");
}

#[test]
fn a_project_is_a_heading_gray_label_at_the_name_column_with_the_small_add_button() {
    let theme = test_theme();
    let colors = &theme.colors;
    let mut app = projects_app();
    let buffer = show(&mut app, AgentsTab::Projects);
    let (y, inner, name) = row_named(&buffer, "WEBSITE");
    assert_eq!(name, column(NAME_COLUMN), "the label at the name column");
    let label = &buffer[(inner + name, y)];
    assert_eq!(label.fg, colors.list_secondary, "a heading's gray");
    let folder = &buffer[(inner + column(ROW_INSET), y)];
    assert_eq!(folder.fg, design::icon_color(&theme), "the folder");

    // The button ` + `: its padding blank, the last one the row's inset.
    let button = crate::app::project_add_button();
    let right = right_border(&buffer, y, inner + name);
    let start = right - column(button.width());
    let drawn: String = (start..right).map(|x| buffer[(x, y)].symbol()).collect();
    assert_eq!(drawn, button.text(false));
    assert_eq!(button.size.padding(), ROW_INSET, "it ends one inset in");
    let plus = right - column(ROW_INSET) - 1;
    assert_eq!(buffer[(plus, y)].fg, colors.muted, "at rest");

    mouse_at(&mut app, MouseEventKind::Moved, (start, y));
    assert!(matches!(app.hover(), Some(HoverTarget::AddToProject(_))));
    let lit = &render_buffer(&mut app, 140)[(plus, y)];
    let hover = design::button_hover(&theme);
    assert_eq!(Some(lit.fg), hover.fg, "lit under the pointer");
    assert_eq!(Some(lit.bg), hover.bg);
}

#[test]
fn fold_chevrons_on_agent_rows_are_the_fold_icons_in_the_icon_column() {
    let mut app = projects_app();
    let buffer = show(&mut app, AgentsTab::Projects);
    assert_icon_row(&buffer, "Lead", Icon::FoldOpen.fallback());

    app.set_host_icons(true);
    let hosted = show(&mut app, AgentsTab::Projects);
    let (y, inner, _) = row_named(&hosted, "Lead");
    let icon = IconView::new(
        Icon::FoldOpen,
        IconSize::Small,
        design::icon_color(&test_theme()),
    );
    let cells: String = (0..column(icon.width()))
        .map(|dx| hosted[(inner + column(ROW_INSET) + dx, y)].symbol())
        .collect();
    assert_eq!(
        cells,
        icon.text(true),
        "the hosted chevron, a blank after it"
    );

    let mut app = crate::App::new();
    app.process_command(UiCommand::SetArchivedAgents(vec![
        AgentSummary {
            id: "dd".into(),
            name: "Drafter".into(),
            ..AgentSummary::default()
        },
        AgentSummary {
            id: "ee".into(),
            name: "checker".into(),
            depth: 1,
            ..AgentSummary::default()
        },
    ]));
    let archive = show(&mut app, AgentsTab::Archive);
    assert_icon_row(&archive, "Drafter", Icon::FoldClosed.fallback());
}

#[test]
fn an_agents_archive_action_is_the_small_button_and_its_box_is_the_click() {
    let theme = test_theme();
    let mut app = projects_app();
    let buffer = show(&mut app, AgentsTab::Projects);
    let (y, _, _) = row_named(&buffer, "Solo");
    let (name, _) = find_cell(&buffer, y, "Solo").expect("the agent");
    mouse_at(&mut app, MouseEventKind::Moved, (name, y));
    let hovered = render_buffer(&mut app, 140);
    let archive = Icon::Archive.fallback();
    let (icon, cell) = find_cell(&hovered, y, archive).expect("the archive button");
    assert_eq!(cell.fg, design::button_text(&theme).fg, "at rest");

    // ` 📦 `: the padding each side and the icon's two cells are the
    // button; the cell before it is the row.
    let button = AgentButton::Archive.button();
    let padding = column(button.size.padding());
    let start = icon - padding;
    for x in start..start + column(button.width()) {
        mouse_at(&mut app, MouseEventKind::Moved, (x, y));
        assert!(
            matches!(app.hover(), Some(HoverTarget::ArchiveAgent(_))),
            "column {x}: {:?}",
            app.hover()
        );
    }
    mouse_at(&mut app, MouseEventKind::Moved, (start - 1, y));
    assert!(matches!(app.hover(), Some(HoverTarget::ProjectRow(_))));
}

#[test]
fn the_bars_icon_tabs_are_the_large_icon_box() {
    let mut app = crate::App::new();
    let rows = render_rows(&mut app, 140);
    let (bar, cells) = header_bar(&rows, "🔧");
    let icons = &cells[cells.len() - AgentsTab::ICON_TABS.len()..];
    assert!(
        icons
            .iter()
            .all(|&width| width == IconSize::Large.columns()),
        "{icons:?}"
    );
    for tab in AgentsTab::ICON_TABS {
        let icon = tab.icon().expect("an icon tab");
        let large = IconView::new(icon, IconSize::Large, design::icon_color(&test_theme()));
        assert!(
            rows[bar].contains(&large.text(false)),
            "{tab:?}: {:?} in {}",
            large.text(false),
            rows[bar]
        );
    }
}

/// The icon column's first cell on CHANNELS' row of `slug`, and whether
/// the frame recorded it as a centred icon.
fn channel_icon(app: &mut crate::App, slug: &str) -> (ratatui::buffer::Cell, bool) {
    let buffer = show(app, AgentsTab::Channels);
    let (y, inner, _) = row_named(&buffer, slug);
    let x = inner + column(ROW_INSET);
    let centred = (app.content_runs().iter())
        .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(x, y));
    (buffer[(x, y)].clone(), centred)
}

#[test]
fn a_one_column_mark_is_centred_only_where_the_front_end_draws_icons() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            ..crate::events::ChannelSummary::default()
        },
    ]));
    let (plain, centred) = channel_icon(&mut app, "zode");
    assert_eq!(plain.symbol(), "#");
    assert!(!centred, "a terminal");

    app.set_icon_font(true);
    let (_, centred) = channel_icon(&mut app, "zode");
    assert!(!centred, "a terminal's icon font");

    app.set_icon_font(false);
    app.set_host_icons(true);
    let (hosted, centred) = channel_icon(&mut app, "zode");
    assert_eq!(hosted.symbol(), "#");
    assert!(centred, "the desktop");
}
