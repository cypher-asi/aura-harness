//! The side panel's bar: FILES, REPO, TRACE and TASKS, then PROCESSES'
//! pulse and HOST's computer as icon tabs, then the `*` and `⤢` buttons.

use super::*;
use crate::Theme;

/// Where the side panel's bar `width` columns wide puts its buttons,
/// PROCESSES' and HOST's icons among them.
fn side_end(width: u16, (scope, expand): (bool, bool)) -> BarEnd {
    let icon = SidePanelTab::Host.icon_glyph();
    let leads = [PULSE];
    bar_end(
        Rect::new(0, 0, width, 3),
        &leads,
        (icon, scope, expand),
        |width| SidePanelTab::layout(width, false),
    )
}

/// What the terminal writes for PROCESSES' icon.
const PULSE: &str = crate::Icon::Activity.fallback();

/// The side panel's header bar `width` columns wide, ending in
/// PROCESSES' and HOST's icons and the buttons asked for.
fn side_header(
    width: u16,
    buttons: (bool, bool),
    (on, active): (bool, SidePanelTab),
) -> PanelHeader<'static, SidePanelTab> {
    let end = side_end(width, buttons);
    PanelHeader {
        tabs: Tabs {
            icon_tab: Some(IconTab {
                tab: SidePanelTab::Host,
                icon: SidePanelTab::Host.icon_glyph().unwrap(),
                cell: end.icon,
            }),
            lead_icons: end
                .leads
                .iter()
                .map(|&cell| IconTab {
                    tab: SidePanelTab::Processes,
                    icon: PULSE,
                    cell: Some(cell),
                })
                .collect(),
            ..Tabs::new(SidePanelTab::layout(end.tabs, false), Some(active), None)
        },
        title: None,
        info: None,
        close: None,
        expand: buttons.1.then_some(ExpandButton {
            expanded: false,
            hovered: false,
            cell: end.expand,
        }),
        scope: buttons.0.then_some(ScopeButton {
            on,
            hovered: false,
            cell: end.scope,
        }),
        hosted: false,
    }
}

/// [`side_header`] drawn on a screen ten rows tall.
fn draw_side(width: u16, buttons: (bool, bool), state: (bool, SidePanelTab)) -> Buffer {
    draw(width, 10, &side_header(width, buttons, state))
}

#[test]
fn scoped_bars_end_in_a_star_button_lit_while_on() {
    let end = side_end(41, (true, false));
    assert_eq!(end.tabs, 28);
    assert_eq!(end.leads, [Rect::new(28, 1, 3, 1)]);
    assert_eq!(end.icon, Some(Rect::new(32, 1, 4, 1)));
    assert_eq!(end.scope, Some(Rect::new(37, 1, 3, 1)));
    assert_eq!(end.expand, None);
    let off = draw_side(41, (true, false), (false, SidePanelTab::Files));
    assert_eq!(row(&off, 0), "┌──────┬──────┬──────┬─────┬───┬────┬───┐");
    assert_eq!(row(&off, 1), "│FILES │ REPO │TRACE │TASKS│ ∿ │ 🖥  │ * │");
    assert_eq!(row(&off, 2), "└──────┴──────┴──────┴─────┴───┴────┴───┘");
    let colors = Theme::cyber().colors;
    assert_eq!(off[(38, 1)].style().fg, Some(colors.muted));

    let on = draw_side(41, (true, false), (true, SidePanelTab::Files));
    assert_eq!(on[(38, 1)].style().fg, Some(colors.text));
    assert!(!on[(38, 1)].style().add_modifier.contains(Modifier::BOLD));
    assert_eq!(on[(36, 1)].style().fg, Some(colors.success));

    let narrow = side_end(16, (true, false));
    assert_eq!(
        (narrow.tabs, narrow.icon, narrow.scope, narrow.leads.len()),
        (16, None, None, 0)
    );
}

#[test]
fn hosts_icon_is_a_tab_lit_while_shown_and_centered() {
    let colors = Theme::cyber().colors;
    let off = draw_side(41, (true, false), (false, SidePanelTab::Files));
    assert_eq!(off[(33, 1)].symbol(), "🖥");
    assert_eq!(off[(33, 1)].style().fg, Some(colors.muted));
    let shown = draw_side(41, (true, false), (false, SidePanelTab::Host));
    for x in 32..36 {
        let style = shown[(x, 1)].style();
        assert_eq!(style.fg, Some(colors.text), "column {x}");
        assert!(!style.add_modifier.contains(Modifier::BOLD), "column {x}");
    }
    assert_eq!(shown[(31, 1)].style().fg, Some(colors.success));
    assert_eq!(shown[(36, 1)].style().fg, Some(colors.success));
    assert_eq!(
        shown[(9, 1)].style().fg,
        Some(colors.muted),
        "the REPO label is not lit"
    );
}

#[test]
fn processes_pulse_is_a_tab_left_of_hosts_lit_while_shown() {
    let colors = Theme::cyber().colors;
    let off = draw_side(41, (true, false), (false, SidePanelTab::Files));
    assert_eq!(off[(29, 1)].symbol(), PULSE);
    assert_eq!(off[(29, 1)].style().fg, Some(colors.muted));
    let shown = draw_side(41, (true, false), (false, SidePanelTab::Processes));
    for x in 28..31 {
        let style = shown[(x, 1)].style();
        assert_eq!(style.fg, Some(colors.text), "column {x}");
        assert!(!style.add_modifier.contains(Modifier::BOLD), "column {x}");
    }
    assert_eq!(shown[(27, 1)].style().fg, Some(colors.success));
    assert_eq!(shown[(31, 1)].style().fg, Some(colors.success));
    assert_eq!(
        shown[(33, 1)].style().fg,
        Some(colors.muted),
        "HOST's icon is not lit"
    );
}

#[test]
fn the_side_bars_tabs_are_as_tall_as_its_icons() {
    // A terminal draws in whole cells: every tab and icon is the bar's
    // one label row, between the same top and bottom frame lines.
    for width in [34, 41, 44] {
        let end = side_end(width, (true, true));
        let icons: Vec<Rect> = end
            .leads
            .iter()
            .copied()
            .chain(end.icon)
            .chain(end.scope)
            .chain(end.expand)
            .collect();
        assert_eq!(icons.len(), 4, "{width}");
        for icon in icons {
            assert_eq!((icon.y, icon.height), (1, 1), "{width}: {icon:?}");
        }
        let buffer = draw_side(width, (true, true), (false, SidePanelTab::Files));
        assert!(!row(&buffer, 0).contains(' '), "one top line: {width}");
        assert!(!row(&buffer, 2).contains(' '), "one bottom line: {width}");
    }
}

#[test]
fn the_expand_button_sits_right_of_the_star_button() {
    let end = side_end(44, (true, true));
    assert_eq!(end.tabs, 27);
    assert_eq!(end.leads, [Rect::new(27, 1, 3, 1)]);
    assert_eq!(end.icon, Some(Rect::new(31, 1, 4, 1)));
    assert_eq!(end.scope, Some(Rect::new(36, 1, 3, 1)));
    assert_eq!(end.expand, Some(Rect::new(40, 1, 3, 1)));
    let buffer = draw_side(44, (true, true), (false, SidePanelTab::Files));
    assert_eq!(
        row(&buffer, 0),
        "┌──────┬──────┬─────┬─────┬───┬────┬───┬───┐"
    );
    assert_eq!(
        row(&buffer, 1),
        "│FILES │ REPO │TRACE│TASKS│ ∿ │ 🖥  │ * │ ⤢ │"
    );
    assert_eq!(
        row(&buffer, 2),
        "└──────┴──────┴─────┴─────┴───┴────┴───┴───┘"
    );
}

#[test]
fn narrow_bars_tighten_their_buttons_for_full_labels_then_drop_the_expand_button() {
    // Four full labels and their dividers need 25 columns. Padded
    // buttons leave them that from 42 columns; tight ones from 34, so a
    // bar between keeps its labels whole and tightens its buttons. At 33
    // a label shortens; at 25 the expand button goes, and under 20
    // there are no buttons.
    let header = |width| side_header(width, (true, true), (false, SidePanelTab::Files));
    let padded = side_end(42, (true, true));
    assert_eq!(padded.expand, Some(Rect::new(38, 1, 3, 1)));
    let buffer = draw(42, 10, &header(42));
    assert_eq!(
        row(&buffer, 1),
        "│FILES│REPO │TRACE│TASKS│ ∿ │ 🖥  │ * │ ⤢ │"
    );

    let end = side_end(34, (true, true));
    assert_eq!(end.tabs, 25);
    assert_eq!(end.leads, [Rect::new(25, 1, 1, 1)]);
    assert_eq!(end.icon, Some(Rect::new(27, 1, 2, 1)));
    assert_eq!(end.scope, Some(Rect::new(30, 1, 1, 1)));
    assert_eq!(end.expand, Some(Rect::new(32, 1, 1, 1)));
    let buffer = draw(34, 10, &header(34));
    assert_eq!(row(&buffer, 0), "┌─────┬─────┬─────┬─────┬─┬──┬─┬─┐");
    assert_eq!(row(&buffer, 1), "│FILES│REPO │TRACE│TASKS│∿│🖥 │*│⤢│");
    assert_eq!(row(&buffer, 2), "└─────┴─────┴─────┴─────┴─┴──┴─┴─┘");

    let buffer = draw(33, 10, &header(33));
    assert_eq!(row(&buffer, 1), "│FILES│REPO │TRACE│TSK │∿│🖥 │*│⤢│");

    let end = side_end(26, (true, true));
    assert_eq!(end.tabs, 17);
    assert_eq!(end.expand, Some(Rect::new(24, 1, 1, 1)));

    let end = side_end(25, (true, true));
    assert_eq!(end.expand, None, "the expand button goes first");
    assert_eq!((end.tabs, end.scope), (18, Some(Rect::new(23, 1, 1, 1))));
    assert_eq!(end.icon, Some(Rect::new(20, 1, 2, 1)));

    let bare = side_end(19, (true, true));
    assert_eq!(
        (bare.tabs, bare.icon, bare.scope, bare.expand),
        (19, None, None, None)
    );
}
