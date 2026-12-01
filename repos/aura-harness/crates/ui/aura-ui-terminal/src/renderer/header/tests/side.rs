//! The side panel's header bar: HOST's icon and its star, expand and
//! close buttons.

use super::*;

/// Where the side panel's bar `width` columns wide puts its buttons,
/// HOST's icon among them.
fn side_end(width: u16, (scope, expand): (bool, bool)) -> BarEnd {
    let icon = SidePanelTab::Host.icon();
    bar_end(Rect::new(0, 0, width, 3), (icon, scope, expand), |width| {
        SidePanelTab::layout(width, false)
    })
}

/// The side panel's header bar `width` columns wide, ending in HOST's
/// icon and the buttons asked for.
fn side_header(
    width: u16,
    buttons: (bool, bool),
    (on, active): (bool, SidePanelTab),
) -> PanelHeader<'static, SidePanelTab> {
    let end = side_end(width, buttons);
    PanelHeader {
        layout: SidePanelTab::layout(end.tabs, false),
        active: Some(active),
        hovered: None,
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
        lead_icons: Vec::new(),
        icon_tab: Some(IconTab {
            tab: SidePanelTab::Host,
            icon: SidePanelTab::Host.icon().unwrap(),
            cell: end.icon,
        }),
        focused: false,
        hosted: false,
    }
}

/// [`side_header`] drawn on a screen ten rows tall.
fn draw_side(width: u16, buttons: (bool, bool), state: (bool, SidePanelTab)) -> Buffer {
    draw(width, 10, &side_header(width, buttons, state))
}

#[test]
fn scoped_bars_end_in_a_star_button_lit_while_on() {
    let end = side_end(35, (true, false));
    assert_eq!(end.tabs, 26);
    assert_eq!(end.icon, Some(Rect::new(26, 1, 4, 1)));
    assert_eq!(end.scope, Some(Rect::new(31, 1, 3, 1)));
    assert_eq!(end.expand, None);
    let off = draw_side(35, (true, false), (false, SidePanelTab::Sandbox));
    assert_eq!(row(&off, 0), "┌────┬────┬────┬────┬────┬────┬───┐");
    assert_eq!(row(&off, 1), "│SBX │REPO│PRC │TRC │TSK │ 🖥  │ * │");
    assert_eq!(row(&off, 2), "└────┴────┴────┴────┴────┴────┴───┘");
    let colors = Theme::cyber().colors;
    assert_eq!(off[(32, 1)].style().fg, Some(colors.muted));

    let on = draw_side(35, (true, false), (true, SidePanelTab::Sandbox));
    assert_eq!(on[(32, 1)].style().fg, Some(colors.text));
    assert!(!on[(32, 1)].style().add_modifier.contains(Modifier::BOLD));
    assert_eq!(on[(30, 1)].style().fg, Some(colors.success));

    let narrow = side_end(16, (true, false));
    assert_eq!((narrow.tabs, narrow.icon, narrow.scope), (16, None, None));
}

#[test]
fn hosts_icon_is_a_tab_lit_while_shown_and_centered() {
    let colors = Theme::cyber().colors;
    let off = draw_side(35, (true, false), (false, SidePanelTab::Sandbox));
    assert_eq!(off[(27, 1)].symbol(), "🖥");
    assert_eq!(off[(27, 1)].style().fg, Some(colors.muted));
    let shown = draw_side(35, (true, false), (false, SidePanelTab::Host));
    for x in 26..30 {
        let style = shown[(x, 1)].style();
        assert_eq!(style.fg, Some(colors.text), "column {x}");
        assert!(!style.add_modifier.contains(Modifier::BOLD), "column {x}");
    }
    assert_eq!(shown[(25, 1)].style().fg, Some(colors.success));
    assert_eq!(shown[(30, 1)].style().fg, Some(colors.success));
    assert_eq!(
        shown[(6, 1)].style().fg,
        Some(colors.muted),
        "the REPO label is not lit"
    );
}

#[test]
fn the_expand_button_sits_right_of_the_star_button() {
    let end = side_end(44, (true, true));
    assert_eq!(end.tabs, 31);
    assert_eq!(end.icon, Some(Rect::new(31, 1, 4, 1)));
    assert_eq!(end.scope, Some(Rect::new(36, 1, 3, 1)));
    assert_eq!(end.expand, Some(Rect::new(40, 1, 3, 1)));
    let buffer = draw_side(44, (true, true), (false, SidePanelTab::Sandbox));
    assert_eq!(
        row(&buffer, 0),
        "┌─────┬─────┬─────┬─────┬─────┬────┬───┬───┐"
    );
    assert_eq!(
        row(&buffer, 1),
        "│ SBX │REPO │ PRC │TRACE│TASKS│ 🖥  │ * │ ⤢ │"
    );
    assert_eq!(
        row(&buffer, 2),
        "└─────┴─────┴─────┴─────┴─────┴────┴───┴───┘"
    );
}

#[test]
fn narrow_bars_tighten_their_buttons_then_drop_the_expand_button() {
    // Five short labels and their dividers need 21 columns: 34 leaves
    // them that beside HOST's icon and two buttons, padded, 33 does
    // not. Tight ones leave them room down to 28; at 27 the expand
    // button goes, and under 20 there are no buttons.
    let end = side_end(34, (true, true));
    assert_eq!(end.tabs, 21);
    assert_eq!(end.icon, Some(Rect::new(21, 1, 4, 1)));
    assert_eq!(end.scope, Some(Rect::new(26, 1, 3, 1)));
    assert_eq!(end.expand, Some(Rect::new(30, 1, 3, 1)));
    let header = |width| side_header(width, (true, true), (false, SidePanelTab::Sandbox));
    let buffer = draw(34, 10, &header(34));
    assert_eq!(row(&buffer, 1), "│SBX│RPO│PRC│TRC│TSK│ 🖥  │ * │ ⤢ │");

    let end = side_end(33, (true, true));
    assert_eq!(end.tabs, 26);
    assert_eq!(end.icon, Some(Rect::new(26, 1, 2, 1)));
    assert_eq!(end.scope, Some(Rect::new(29, 1, 1, 1)));
    assert_eq!(end.expand, Some(Rect::new(31, 1, 1, 1)));
    let buffer = draw(33, 10, &header(33));
    assert_eq!(row(&buffer, 0), "┌────┬────┬────┬────┬────┬──┬─┬─┐");
    assert_eq!(row(&buffer, 1), "│SBX │REPO│PRC │TRC │TSK │🖥 │*│⤢│");
    assert_eq!(row(&buffer, 2), "└────┴────┴────┴────┴────┴──┴─┴─┘");

    let end = side_end(28, (true, true));
    assert_eq!(end.tabs, 21);
    assert_eq!(end.expand, Some(Rect::new(26, 1, 1, 1)));

    let end = side_end(27, (true, true));
    assert_eq!(end.expand, None, "the expand button goes first");
    assert_eq!((end.tabs, end.scope), (22, Some(Rect::new(25, 1, 1, 1))));
    assert_eq!(end.icon, Some(Rect::new(22, 1, 2, 1)));

    let bare = side_end(19, (true, true));
    assert_eq!(
        (bare.tabs, bare.icon, bare.scope, bare.expand),
        (19, None, None, None)
    );
}

#[test]
fn tabs_too_many_for_a_tight_button_keep_a_padded_one() {
    // Five short labels and their dividers need 21 columns, more than
    // a 21-column bar leaves beside even one tight button.
    const SHORT: [&str; 5] = ["ONE", "TWO", "SIX", "TEN", "ART"];
    let five = |width| TabLayout::new([0, 1, 2, 3, 4], |i| SHORT[i], |i| SHORT[i], width);
    let clipped = bar_end(Rect::new(0, 0, 21, 3), (None, true, true), five);
    assert_eq!(clipped.expand, None);
    assert_eq!(
        (clipped.tabs, clipped.scope),
        (17, Some(Rect::new(17, 1, 3, 1))),
        "tabs that fit beside nothing keep a padded button"
    );
}

#[test]
fn the_expand_button_sits_left_of_a_close_button() {
    let header = PanelHeader::<()> {
        layout: TabLayout::untabbed(30),
        active: None,
        hovered: None,
        title: Some(Title::Name("RECORD #60")),
        info: Some(HeaderInfo::count(128, "LINES", Color::Gray)),
        close: Some(false),
        expand: Some(ExpandButton {
            expanded: false,
            hovered: false,
            cell: expand_cell(Rect::new(0, 0, 30, 3), true),
        }),
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: true,
        hosted: false,
    };
    let buffer = draw(30, 10, &header);
    assert_eq!(row(&buffer, 1), "│ RECORD #60   128 LINES ⤢ ✕ │");
    assert_eq!(
        expand_cell(Rect::new(0, 0, 30, 3), true),
        Some(Rect::new(24, 1, 2, 1))
    );
}
