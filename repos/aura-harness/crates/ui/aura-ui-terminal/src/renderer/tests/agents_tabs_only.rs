//! The agents panel shows its tab bar and, under it, the shown tab's
//! list alone: no other tab's heading is drawn in its body, on any tab,
//! and the bar stays the same, CHANNELS, PROJECTS, AGENTS and WORKFLOWS
//! as labelled tabs followed by ARCHIVE's, INTEGRATIONS' and BENCH's
//! icons.

use super::*;
use crate::app::{AgentsTab, PaneTab};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

/// The icons ending the bar, from left to right: ARCHIVE's box,
/// INTEGRATIONS' plug and BENCH's wrench.
const ICONS: [&str; 3] = ["📦", "🔌", "🔧"];

/// What each tab's own list shows in a new app: its search row's
/// placeholder, which only that list draws.
fn own_content(tab: AgentsTab) -> &'static str {
    match tab {
        AgentsTab::Channels => "Search channels",
        AgentsTab::Projects => "Search projects",
        AgentsTab::Roster => "Search agents",
        AgentsTab::Bench => "Search benchmarks",
        AgentsTab::Archive => "Search archive",
        AgentsTab::Integrations => "Search integrations",
        AgentsTab::Workflows => "Search workflows",
    }
}

/// The agents panel as drawn in `rows`: its tab bar's row, and its
/// body's rows inside the border, cut to the panel's columns.
struct Panel {
    bar: String,
    body: Vec<String>,
}

fn agents_panel_of(rows: &[String]) -> Panel {
    let bar = line_with(rows, "🔧");
    let chars = |row: usize| rows[row].chars().collect::<Vec<char>>();
    let frame = chars(bar - 1);
    let left = frame
        .iter()
        .position(|&c| c == '┌')
        .expect("the bar's frame");
    let right = frame
        .iter()
        .position(|&c| c == '┐')
        .expect("the bar's frame");
    let top = bar + 2;
    assert_eq!(chars(top)[left], '┌', "the body right under the bar");
    let bottom = (top + 1..rows.len())
        .find(|&row| chars(row)[left] == '└')
        .expect("the body's bottom border");
    let cut = |row: usize| chars(row)[left + 1..right].iter().collect::<String>();
    Panel {
        bar: cut(bar),
        body: (top + 1..bottom).map(cut).collect(),
    }
}

/// A new app with `tab` shown, drawn 140 by 40.
fn shown(tab: AgentsTab) -> (crate::App, Panel) {
    let mut app = crate::App::new();
    app.select_pane_tab(PaneTab::Agents(tab));
    app.settle_tab_swipes();
    let rows = render_rows_sized(&mut app, 140, 40);
    let panel = agents_panel_of(&rows);
    (app, panel)
}

#[test]
fn every_tab_shows_its_own_list_and_no_other_tabs_heading() {
    for tab in AgentsTab::ALL {
        let (app, panel) = shown(tab);
        assert_eq!(app.agents_tab(), tab);
        for other in AgentsTab::ALL {
            let heading = panel.body.iter().find(|row| row.contains(other.label()));
            assert!(
                heading.is_none(),
                "{tab:?} draws {other:?}'s heading: {:#?}",
                panel.body
            );
        }
        assert!(
            !panel.body.iter().any(|row| row.contains('▸')),
            "{tab:?} draws a folded heading: {:#?}",
            panel.body
        );
        let own = own_content(tab);
        assert!(
            panel.body.iter().any(|row| row.contains(own)),
            "{tab:?} shows {own:?}: {:#?}",
            panel.body
        );
    }
}

#[test]
fn every_tab_leads_with_its_search_row_and_pins_no_new_row() {
    for tab in AgentsTab::ALL {
        let (_, panel) = shown(tab);
        let first = panel.body.first().expect("a body");
        assert!(
            first.contains(own_content(tab)) && first.contains('⌕'),
            "{tab:?}'s search row is the first: {:#?}",
            panel.body
        );
        assert!(
            !panel.body.iter().any(|row| row.contains("New ")),
            "{tab:?} pins no new row: {:#?}",
            panel.body
        );
        let plus = first.trim_end().ends_with('+');
        let makes = !matches!(tab, AgentsTab::Archive | AgentsTab::Integrations);
        assert_eq!(plus, makes, "{tab:?}'s search row ends in +: {first:?}");
    }
    let (_, panel) = shown(AgentsTab::Integrations);
    let last = panel.body.last().expect("a body");
    assert!(last.contains("Vault"), "› Vault stays pinned: {last:?}");
}

/// The bar's labelled tabs (long or short) and icons, with where each
/// starts in `bar`, in the order they are drawn.
fn tab_strip(bar: &str) -> Vec<(usize, &'static str)> {
    let mut found: Vec<(usize, &'static str)> = AgentsTab::LABELLED
        .into_iter()
        .filter_map(|tab| {
            [tab.label(), tab.short_label()]
                .into_iter()
                .find_map(|name| bar.find(name).map(|at| (at, name)))
        })
        .chain(
            ICONS
                .into_iter()
                .filter_map(|icon| bar.find(icon).map(|at| (at, icon))),
        )
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn the_tab_bar_is_four_labelled_tabs_then_three_icons_on_every_tab() {
    let labelled = |tab: AgentsTab| [tab.label(), tab.short_label()];
    let mut bars = Vec::new();
    for tab in AgentsTab::ALL {
        let (_, panel) = shown(tab);
        let strip: Vec<&str> = tab_strip(&panel.bar)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(strip.len(), 7, "{tab:?}: {}", panel.bar);
        for (name, expected) in strip.iter().zip(AgentsTab::LABELLED) {
            assert!(labelled(expected).contains(name), "{tab:?}: {}", panel.bar);
        }
        assert_eq!(strip[4..], ICONS, "{tab:?}: {}", panel.bar);
        bars.push(panel.bar);
    }
    assert!(
        bars.windows(2).all(|pair| pair[0] == pair[1]),
        "the bar reads the same on every tab: {bars:#?}"
    );
}

/// The cell of `tab`'s tab on the bar: its label, long or short, or its
/// icon.
fn tab_cell(buffer: &ratatui::buffer::Buffer, tab: AgentsTab) -> (u16, u16) {
    let row = row_of(buffer, "🔧");
    let glyph = tab.icon().map(crate::Icon::fallback);
    let names = [glyph, Some(tab.label()), Some(tab.short_label())];
    let (column, _) = names
        .into_iter()
        .flatten()
        .find_map(|name| find_cell(buffer, row, name))
        .unwrap_or_else(|| panic!("no tab for {tab:?}"));
    (column, row)
}

#[test]
fn clicking_a_tab_shows_its_list_alone() {
    let mut app = crate::App::new();
    let tabs = AgentsTab::LABELLED.into_iter().chain(AgentsTab::ICON_TABS);
    for tab in tabs.rev() {
        let buffer = render_buffer(&mut app, 140);
        let at = tab_cell(&buffer, tab);
        mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
        mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
        assert_eq!(app.agents_tab(), tab);
        app.settle_tab_swipes();
        let panel = agents_panel_of(&render_rows_sized(&mut app, 140, 40));
        assert!(
            panel.body.iter().any(|row| row.contains(own_content(tab))),
            "{tab:?}: {:#?}",
            panel.body
        );
        assert!(
            !panel.body.iter().any(|row| row.contains(tab.label())),
            "no heading of its own either: {:#?}",
            panel.body
        );
    }
}

#[test]
fn alt_digits_keep_their_numbers() {
    let mut app = crate::App::new();
    for (digit, tab) in [
        ('5', AgentsTab::Archive),
        ('7', AgentsTab::Workflows),
        ('4', AgentsTab::Bench),
        ('6', AgentsTab::Integrations),
    ] {
        app.handle_key(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::ALT));
        assert_eq!(app.agents_tab(), tab);
    }
}
