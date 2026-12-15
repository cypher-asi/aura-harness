//! The side panels' info documents, POLICIES, HOST and a channel's INFO,
//! paint from their views exactly as from the grid: as they come,
//! scrolled, with a button under the pointer and under an open menu. Their
//! lines are single-line list rows, as tall as every list's.

use super::fixtures::{agent, seed};
use super::panels::{band_of, on_row, same_both_ways, view_of};
use crate::geom::Point;
use crate::shell::tests::{stage, Stage};
use crate::tab_bar;
use aura_ui::events::{ChannelSummary, PolicyView, ToolPolicyState, ToolPolicyView, UiCommand};
use aura_ui::host::{HostAction, HostFact, HostLink, HostSection, HostView, PlacementView};
use aura_ui::{ApprovalLevel, PermissionMode};
use aura_ui_terminal::components::InfoBlock;
use aura_ui_terminal::view::DocView;
use aura_ui_terminal::{AgentsTab, ListBand, PaneTab, RecordsTab, SidePanelTab};
use winit::event::{MouseButton, MouseScrollDelta};

const POLICIES: PaneTab = PaneTab::Records(RecordsTab::Policies);
const HOST: PaneTab = PaneTab::Side(SidePanelTab::Host);
const INFO: PaneTab = PaneTab::Side(SidePanelTab::ChannelInfo);
const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);

fn open(h: &mut Stage, tab: PaneTab) {
    h.shell.tabs.front_mut().tui.select_pane_tab(tab);
    h.shell.frame(h.now);
}

/// The document `tab` shows.
fn document(h: &Stage, tab: PaneTab) -> DocView {
    let view = view_of(h, tab);
    view.document().expect("the tab shows a document").clone()
}

/// `band`'s rows are single-line list rows, as every side panel's lists
/// have: taller than a grid row, a heading as tall as a line.
fn assert_single_line_rows(h: &Stage, band: &ListBand, what: &str) {
    let cell = h.shell.metrics.cell.height;
    assert!(f32::from(band.tall) > cell, "{what}: {band:?} is not flat");
    assert_eq!(
        band.single, band.tall,
        "{what}: a heading is a line's height"
    );
}

/// Turn the wheel down `notches` over the document `tab` shows.
fn wheel_down(h: &mut Stage, tab: PaneTab, notches: usize) {
    h.shell.pointer_moved(on_row(h, tab, 1));
    for _ in 0..notches {
        h.shell.wheel(MouseScrollDelta::LineDelta(0.0, -1.0), h.now);
        h.shell.frame(h.now);
    }
}

/// The window point in the middle of the second cell of `text` on screen.
/// A hosted panel's rows are blank, so the words are read from its view.
pub(super) fn point_of(h: &Stage, text: &str) -> Point {
    let (x, y) = find_text(h, text).unwrap_or_else(|| panic!("no {text:?} on screen"));
    let (cell, area) = (h.shell.metrics.cell, h.shell.grid_area());
    let origin = h.shell.metrics.origin(area, h.shell.cols);
    let top = origin.y + tab_bar::height(&h.shell.metrics);
    #[allow(clippy::cast_precision_loss)]
    let left = origin.x + (x as f32 + 1.5) * cell.width;
    // A list row at a taller pitch is pointed at where its band paints it.
    let (col, row) = (
        u16::try_from(x + 1).unwrap_or(u16::MAX),
        u16::try_from(y).unwrap_or(u16::MAX),
    );
    let bands = h.shell.tabs.front().tui.list_bands();
    let band = (bands.iter()).find(|band| band.rows.contains(&row) && band.columns.contains(&col));
    if let Some(band) = band {
        let grid = (h.shell.cells.as_slice(), usize::from(h.shell.cols));
        let k = row - band.rows.start;
        let (start, next) = crate::paint::band_row_span(band, h.shell.metrics, grid, k);
        let band_top = top + f32::from(band.rows.start) * cell.height;
        return Point::new(left, band_top + (start + next) / 2.0);
    }
    #[allow(clippy::cast_precision_loss)]
    Point::new(left, top + (y as f32 + 0.5) * cell.height)
}

/// Where `text` is, in a hosted panel's view or, failing that, the cells.
pub(super) fn find_text(h: &Stage, text: &str) -> Option<(usize, usize)> {
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let cols = h.shell.cols;
    let views = h.shell.tabs.front().tui.pane_views();
    for view in views {
        let (buffer, _) = view.draw(cols, &theme);
        for k in 0..view.rows.height {
            let line: String = (0..cols)
                .map(|x| buffer.cell((x, k)).map_or("", |cell| cell.symbol()))
                .collect();
            if let Some(at) = line.find(text) {
                let x = line[..at].chars().count();
                return Some((x, usize::from(view.rows.y + k)));
            }
        }
    }
    let cols = usize::from(cols);
    h.shell
        .cells
        .chunks_exact(cols)
        .enumerate()
        .find_map(|(y, row)| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            let at = line.find(text)?;
            Some((line[..at].chars().count(), y))
        })
}

fn tool(name: &str, state: ToolPolicyState, rule: &str) -> ToolPolicyView {
    ToolPolicyView {
        name: name.into(),
        state,
        decided_by: rule.into(),
    }
}

fn policies() -> PolicyView {
    PolicyView {
        mode: PermissionMode::Agent,
        approval: ApprovalLevel::Yolo,
        policy_hash: "0123456789abcdef".into(),
        action_kinds: vec!["delegate".into(), "reason".into()],
        max_proposals: 8,
        capabilities: vec!["SpawnAgent".into(), "InvokeProcess".into()],
        capability_total: 12,
        scope: "all orgs, projects and agents".into(),
        tools: vec![
            tool(
                "read_file",
                ToolPolicyState::On,
                "user_default.per_tool[read_file]=on",
            ),
            tool(
                "write_file",
                ToolPolicyState::Ask,
                "user_default.fallback=ask",
            ),
            tool("git_push", ToolPolicyState::Off, "mode.plan"),
        ],
        always_allow: vec!["`cargo test` commands".into()],
        session_grants: vec!["read src/".into()],
        commands_confined: true,
        live_prompts: true,
        prompt_timeout_secs: 600,
        ..PolicyView::default()
    }
}

#[test]
fn policies_paint_from_their_view_as_from_the_grid_as_they_scroll() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetPolicies(policies())]);
    open(&mut h, POLICIES);
    same_both_ways("docs-policies", &mut h);
    let band = band_of(
        h.shell.tabs.front().tui.list_bands(),
        &view_of(&h, POLICIES),
    );
    assert_single_line_rows(&h, band.expect("POLICIES' band"), "POLICIES");

    wheel_down(&mut h, POLICIES, 3);
    assert_ne!(document(&h, POLICIES).first, 0, "the wheel scrolled it");
    same_both_ways("docs-policies-scrolled", &mut h);
}

fn host() -> HostView {
    let section = |n: usize| HostSection {
        title: format!("RESOURCES {n}"),
        facts: vec![
            HostFact::new("Memory", "6.0 GiB of 16.0 GiB").with_percent(37.5),
            HostFact::new("Disk", "91 GiB of 100 GiB").with_percent(91.0),
            HostFact::new("Region", "fra"),
        ],
    };
    HostView {
        agent_id: "a1".into(),
        placement: PlacementView::Cloud,
        title: "boxd · aura-re36-3f9c".into(),
        status: "● ready · up 2h 14m".into(),
        sections: (0..6).map(section).collect(),
        actions: vec![HostAction::Pull, HostAction::Sleep],
        project: Vec::new(),
        runners: Vec::new(),
        project_total: None,
        as_of: None,
        links: vec![HostLink {
            label: "web".into(),
            url: "https://web-aura-re36-3f9c.boxd.sh/?aura_preview=0123".into(),
            port: 5173,
            by: None,
        }],
        links_note: None,
    }
}

/// Whether a button of the document `tab` shows is under the pointer.
fn button_lit(h: &Stage, tab: PaneTab) -> bool {
    document(h, tab).doc.blocks.iter().any(|block| match block {
        InfoBlock::Buttons(buttons) => buttons.iter().any(|(_, hovered)| *hovered),
        _ => false,
    })
}

#[test]
fn host_paints_from_its_view_scrolled_to_its_buttons_and_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetHost(Box::new(host()))]);
    open(&mut h, HOST);
    same_both_ways("docs-host", &mut h);
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view_of(&h, HOST));
    assert_single_line_rows(&h, band.expect("HOST's band"), "HOST");

    wheel_down(&mut h, HOST, 40);
    assert_ne!(document(&h, HOST).first, 0, "the wheel scrolled it");
    same_both_ways("docs-host-scrolled", &mut h);

    h.shell.pointer_moved(point_of(&h, " sleep "));
    h.shell.frame(h.now);
    assert!(button_lit(&h, HOST), "the button under the pointer is lit");
    same_both_ways("docs-host-hovered", &mut h);
}

/// `#zode` open, on its INFO.
fn channel_info(h: &mut Stage) {
    seed(h);
    h.apply([UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode release".into(),
        description: "Ship the zode crate and its docs.".into(),
        coordinator_id: "a1".into(),
        members: vec![
            agent("a1", "Agent01", 0, None),
            agent("a2", "Reviewer", 1, None),
        ],
        ..ChannelSummary::default()
    }])]);
    open(h, CHANNELS);
    h.shell.pointer_moved(on_row(h, CHANNELS, 0));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    open(h, INFO);
}

#[test]
fn a_channels_info_paints_from_its_view_and_its_menu_from_the_grid() {
    let mut h = stage();
    channel_info(&mut h);
    same_both_ways("docs-channel-info", &mut h);

    h.shell.pointer_moved(on_row(&h, INFO, 2));
    h.shell.frame(h.now);
    h.shell.button(MouseButton::Right, true, h.now);
    h.shell.button(MouseButton::Right, false, h.now);
    h.shell.frame(h.now);
    let view = view_of(&h, INFO);
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view);
    let band = band.expect("INFO is recorded as a band");
    assert_single_line_rows(&h, band, "INFO");
    let menu = h.shell.tabs.front().tui.overlay().clone();
    assert!(
        band.rows
            .clone()
            .any(|y| band.columns.clone().any(|x| menu.covers(x, y))),
        "the channel's menu is over INFO"
    );
    assert!(
        band.rows.clone().all(|y| band.covered(y).next().is_none()),
        "the band is recorded as with no menu: the menu is a layer over it"
    );
    same_both_ways("docs-channel-info-menu", &mut h);
}

#[test]
fn a_click_on_an_info_heading_folds_its_section_in_the_window() {
    let mut h = stage();
    channel_info(&mut h);
    assert!(find_text(&h, "Ship the zode").is_some(), "open at first");
    h.shell.pointer_moved(point_of(
        &h,
        &format!("{}  CHANNEL", aura_ui::icon::Icon::FoldOpen.hosted()),
    ));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
    assert!(
        find_text(
            &h,
            &format!("{}  CHANNEL", aura_ui::icon::Icon::FoldClosed.hosted())
        )
        .is_some(),
        "its chevron turns"
    );
    assert!(
        find_text(&h, "Ship the zode").is_none(),
        "its lines fold away"
    );
    assert!(find_text(&h, "COORDINATOR").is_some(), "the rest stays");
    same_both_ways("docs-channel-info-folded", &mut h);
}

#[test]
fn a_hosted_heading_chevron_turns_as_carbons_chevron_over_the_next_frames() {
    use crate::shapes::{chevron_in, ChevronFace};
    use aura_ui::icon::Icon;
    use std::time::Duration;

    let mut h = stage();
    channel_info(&mut h);
    h.shell.frame(h.now);
    let label = format!("{}  CHANNEL", Icon::FoldOpen.hosted());
    let (x, y) = find_text(&h, &label).expect("the open heading");
    let y = u16::try_from(y).unwrap();
    let shown = |h: &Stage| h.shell.shown_row(y)[x].symbol().to_string();
    assert_eq!(
        shown(&h),
        Icon::FoldOpen.hosted(),
        "Carbon's chevron, pointing down"
    );

    h.shell.pointer_moved(point_of(&h, &label));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
    let turned = |degrees: f32| chevron_in(ChevronFace::Carbon, degrees).to_string();
    assert_eq!(shown(&h), turned(90.0), "it starts from pointing down");
    h.now += Duration::from_millis(50);
    h.shell.frame(h.now);
    assert!(h.shell.dirty(), "frames keep coming while it turns");
    assert_eq!(shown(&h), turned(26.0), "most of the way round at a third");
    h.now += Duration::from_millis(150);
    h.shell.frame(h.now);
    assert_eq!(shown(&h), Icon::FoldClosed.hosted(), "folded");
    assert!(!h.shell.dirty(), "and the frames stop");
}
