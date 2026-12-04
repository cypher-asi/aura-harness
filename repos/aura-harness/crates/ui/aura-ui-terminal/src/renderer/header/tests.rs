use super::*;
use crate::renderer::tabs::IconTab;
use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier, Terminal};

const TABS: [&str; 2] = ["CHAT", "TERMINAL"];

fn draw<T: Copy + PartialEq>(width: u16, height: u16, header: &PanelHeader<'_, T>) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| {
            let (bar, _) = split(frame.area(), header.hosted);
            let accent = header.tabs.resting_accent();
            render_panel_header(frame, bar, header, accent, &Theme::cyber());
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

fn chat_header(width: u16, hovered: Option<usize>) -> PanelHeader<'static, usize> {
    PanelHeader {
        tabs: Tabs::new(
            TabLayout::new([0, 1], |i| TABS[i], |i| TABS[i], width),
            Some(0),
            hovered,
        ),
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted: false,
    }
}

#[test]
fn tabs_sit_between_dividers_that_join_the_frame() {
    let buffer = draw(40, 10, &chat_header(40, None));
    assert_eq!(row(&buffer, 0), "┌───────────────────┬──────────────────┐");
    assert_eq!(row(&buffer, 1), "│       CHAT        │     TERMINAL     │");
    assert_eq!(row(&buffer, 2), "└───────────────────┴──────────────────┘");
}

#[test]
fn the_selected_tab_is_outlined_in_the_accent() {
    let colors = Theme::cyber().colors;
    let pointed = draw(40, 10, &chat_header(40, Some(1)));
    let active = pointed[(1, 1)].style();
    assert_eq!(active.bg, Some(Color::Reset));
    assert_eq!(active.fg, Some(colors.text));
    assert!(!active.add_modifier.contains(Modifier::BOLD));
    // The first tab's frame. The panel's far corner stays faint.
    assert_eq!(pointed[(0, 0)].style().fg, Some(colors.success));
    assert_eq!(pointed[(0, 1)].style().fg, Some(colors.success));
    assert_eq!(pointed[(20, 1)].style().fg, Some(colors.success));
    assert_eq!(pointed[(39, 0)].style().fg, Some(colors.faint));
    let hovered = pointed[(25, 1)].style();
    assert_eq!(hovered.bg, Some(colors.surface_hover));
    assert_eq!(hovered.fg, Some(colors.muted));

    let idle = draw(40, 10, &chat_header(40, None))[(25, 1)].style();
    assert_eq!(idle.bg, Some(Color::Reset));
    assert_eq!(idle.fg, Some(colors.muted));
}

#[test]
fn tabs_not_drawn_whole_lose_the_dividers_between_them() {
    let header = chat_header(40, None);
    let mut terminal = Terminal::new(TestBackend::new(40, 10)).unwrap();
    let theme = Theme::cyber().with_tab_style(crate::TabStyle::Bottom);
    terminal
        .draw(|frame| {
            let (bar, _) = split(frame.area(), false);
            let accent = header.tabs.resting_accent();
            render_panel_header(frame, bar, &header, accent, &theme);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(row(buffer, 0), "┌".to_string() + &"─".repeat(38) + "┐");
    assert_eq!(row(buffer, 1), "│       CHAT              TERMINAL     │");
    assert_eq!(buffer[(5, 2)].fg, theme.colors.success, "CHAT underlined");
    assert_eq!(buffer[(5, 0)].fg, theme.colors.faint, "not overlined");
}

#[test]
fn short_panels_get_the_tab_row_only() {
    let buffer = draw(40, 5, &chat_header(40, None));
    assert_eq!(row(&buffer, 0), "│       CHAT        │     TERMINAL     │");
    assert_eq!(split(Rect::new(0, 0, 40, 5), false).1.y, 1);
}

#[test]
fn hosted_bars_keep_only_their_frame_for_the_front_end() {
    let header = PanelHeader {
        hosted: true,
        ..chat_header(20, None)
    };
    let buffer = draw(20, 10, &header);
    assert_eq!(row(&buffer, 0), "┌──────────────────┐");
    assert_eq!(row(&buffer, 1), "│                  │");
    assert_eq!(split(Rect::new(0, 0, 20, 10), true).1.y, 2);
    assert_eq!(split(Rect::new(0, 0, 20, 5), true).1.y, 1);
}

#[test]
fn hosted_tabbed_bars_tell_the_front_end_their_tabs() {
    let area = Rect::new(4, 1, 30, 12);
    let bar = Rect::new(4, 1, 30, 2);
    let tabs = PanelHeader {
        tabs: Tabs::new(ChatTab::layout(30), Some(ChatTab::Terminal), None),
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted: true,
    };
    let chrome = tabs.chrome((Pane::Chat, area, bar), None);
    assert_eq!(
        chrome.tabs,
        [
            PaneTab::Chat(ChatTab::Chat),
            PaneTab::Chat(ChatTab::Terminal),
            PaneTab::Chat(ChatTab::Graph),
            PaneTab::Chat(ChatTab::Time),
            PaneTab::Chat(ChatTab::Log)
        ]
    );
    assert_eq!(chrome.active, Some(PaneTab::Chat(ChatTab::Terminal)));
    assert_eq!((chrome.area, chrome.bar), (area, bar));
}

#[test]
fn hosted_titled_bars_tell_the_front_end_their_title_and_info() {
    let area = Rect::new(4, 1, 30, 12);
    let bar = Rect::new(4, 1, 30, 2);
    let titled = PanelHeader::<()> {
        tabs: Tabs::untabbed(30),
        title: Some(Title::Name("KERNEL")),
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        hosted: true,
    };
    let chrome = titled.chrome((Pane::Records, area, bar), None);
    assert!(!chrome.closable);
    assert!(
        PanelHeader {
            close: Some(false),
            ..titled
        }
        .chrome((Pane::Chat, area, bar), None)
        .closable
    );
    assert!(chrome.tabs.is_empty());
    assert_eq!(chrome.title.as_deref(), Some("KERNEL"));
    assert_eq!(chrome.info.as_deref(), Some("128 RECORDS"));
    assert_eq!(chrome.info_short.as_deref(), Some("128"));
    assert_eq!(chrome.info_color, Color::Gray);
}

#[test]
fn titles_are_in_capitals_like_the_tab_labels_and_paths_keep_their_case() {
    let header = |title| PanelHeader::<()> {
        tabs: Tabs::untabbed(30),
        title: Some(title),
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted: false,
    };
    let (area, bar) = (Rect::new(0, 0, 30, 10), Rect::new(0, 0, 30, 2));
    for (title, shown) in [
        (Title::Name("Reviewer · #zode"), "REVIEWER · #ZODE"),
        (Title::Path("src/Main.rs"), "src/Main.rs"),
    ] {
        let header = header(title);
        let drawn = draw(30, 10, &header);
        assert_eq!(row(&drawn, 1), format!("│ {shown:<27}│"));
        let chrome = header.chrome((Pane::Chat, area, bar), None);
        assert_eq!(chrome.title.as_deref(), Some(shown), "the desktop's");
    }
}

#[test]
fn untabbed_bars_show_the_title_and_shorten_the_info() {
    let header = |width| PanelHeader::<()> {
        tabs: Tabs::untabbed(width),
        title: Some(Title::Name("KERNEL")),
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        hosted: false,
    };
    let wide = draw(30, 10, &header(30));
    assert_eq!(row(&wide, 1), "│ KERNEL         128 RECORDS │");
    assert_eq!(wide[(2, 1)].style().bg, Some(Color::Reset));
    assert_eq!(wide[(10, 1)].style().bg, Some(Color::Reset));
    let narrow = draw(16, 10, &header(16));
    assert_eq!(row(&narrow, 1), "│ KERNEL   128 │");
    let tiny = draw(10, 10, &header(10));
    assert_eq!(row(&tiny, 1), "│ KERNEL │");
}

#[test]
fn tabs_with_an_info_cell_keep_the_count_on_the_right() {
    const LABELS: [&str; 2] = ["KERNEL", "MEMBERS"];
    let header = |width| PanelHeader {
        tabs: Tabs::new(
            TabLayout::with_info([0, 1], |i| LABELS[i], |i| &LABELS[i][..3], width),
            Some(0),
            None,
        ),
        title: None,
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        hosted: false,
    };
    let wide = draw(40, 10, &header(40));
    assert_eq!(row(&wide, 0), "┌─────────┬─────────┬──────────────────┐");
    assert_eq!(row(&wide, 1), "│ KERNEL  │ MEMBERS │      128 RECORDS │");
    assert_eq!(row(&wide, 2), "└─────────┴─────────┴──────────────────┘");
    let narrow = draw(28, 10, &header(28));
    assert_eq!(row(&narrow, 1), "│ KERNEL  │ MEMBERS │  128 │");
    let tight = draw(23, 10, &header(23));
    assert_eq!(
        row(&tight, 1),
        "│  KERNEL  │ MEMBERS  │",
        "no room left for it"
    );
}

#[test]
fn closable_bars_end_in_a_close_button_lit_under_the_pointer() {
    let header = |hovered| PanelHeader::<()> {
        tabs: Tabs::untabbed(30),
        title: Some(Title::Name("RECORD #60")),
        info: Some(HeaderInfo::count(128, "LINES", Color::Gray)),
        close: Some(hovered),
        expand: None,
        scope: None,
        hosted: false,
    };
    let idle = draw(30, 10, &header(false));
    assert_eq!(row(&idle, 1), "│ RECORD #60     128 LINES ✕ │");
    assert_eq!(
        close_cell(Rect::new(0, 0, 30, 3)),
        Some(Rect::new(26, 1, 3, 1))
    );
    let colors = Theme::cyber().colors;
    assert_eq!(idle[(27, 1)].style().fg, Some(colors.muted));
    let lit = draw(30, 10, &header(true));
    assert_eq!(lit[(27, 1)].style().bg, Some(colors.surface_hover));
}

#[test]
fn tabbed_bars_end_in_an_expand_button_of_their_own() {
    let bar = Rect::new(0, 0, 40, 3);
    let tabs = tabs_beside_expand(bar);
    assert_eq!(tabs, 36);
    let header = |expanded, hovered| PanelHeader {
        expand: Some(ExpandButton {
            expanded,
            hovered,
            cell: expand_cell(bar, false),
        }),
        ..chat_header(tabs, None)
    };
    let idle = draw(40, 10, &header(false, false));
    assert_eq!(row(&idle, 0), "┌─────────────────┬────────────────┬───┐");
    assert_eq!(row(&idle, 1), "│      CHAT       │    TERMINAL    │ ⤢ │");
    assert_eq!(row(&idle, 2), "└─────────────────┴────────────────┴───┘");
    assert_eq!(expand_cell(bar, false), Some(Rect::new(36, 1, 3, 1)));
    let colors = Theme::cyber().colors;
    assert_eq!(idle[(37, 1)].style().fg, Some(colors.muted));

    let lit = draw(40, 10, &header(true, true));
    assert_eq!(lit[(37, 1)].symbol(), "⤡", "expanded, it restores");
    assert_eq!(lit[(36, 1)].style().bg, Some(colors.surface_hover));

    assert_eq!(tabs_beside_expand(Rect::new(0, 0, 16, 3)), 16);
    assert_eq!(expand_cell(Rect::new(0, 0, 16, 3), false), None);
}

/// Where the side panel's bar `width` columns wide puts its buttons,
/// HOST's icon among them.
fn side_end(width: u16, (scope, expand): (bool, bool)) -> BarEnd {
    let icon = SidePanelTab::Host.icon_glyph();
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
        tabs: Tabs {
            icon_tab: Some(IconTab {
                tab: SidePanelTab::Host,
                icon: SidePanelTab::Host.icon_glyph().unwrap(),
                cell: end.icon,
            }),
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
        tabs: Tabs::untabbed(30),
        title: Some(Title::Name("RECORD #60")),
        info: Some(HeaderInfo::count(128, "LINES", Color::Gray)),
        close: Some(false),
        expand: Some(ExpandButton {
            expanded: false,
            hovered: false,
            cell: expand_cell(Rect::new(0, 0, 30, 3), true),
        }),
        scope: None,
        hosted: false,
    };
    let buffer = draw(30, 10, &header);
    assert_eq!(row(&buffer, 1), "│ RECORD #60  128 LINES ⤢  ✕ │");
    assert_eq!(
        expand_cell(Rect::new(0, 0, 30, 3), true),
        Some(Rect::new(23, 1, 3, 1))
    );
}
