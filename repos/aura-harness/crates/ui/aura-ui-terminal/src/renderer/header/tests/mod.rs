use super::*;
use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier, Terminal};

const TABS: [&str; 2] = ["CHAT", "TERMINAL"];

fn draw<T: Copy + PartialEq>(width: u16, height: u16, header: &PanelHeader<'_, T>) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| {
            let (bar, _) = split(frame.area(), header.hosted);
            render_panel_header(frame, bar, header, &Theme::cyber());
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

fn chat_header(width: u16, focused: bool, hovered: Option<usize>) -> PanelHeader<'static, usize> {
    PanelHeader {
        layout: TabLayout::new([0, 1], |i| TABS[i], |i| TABS[i], width),
        active: Some(0),
        hovered,
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused,
        hosted: false,
    }
}

#[test]
fn tabs_sit_between_dividers_that_join_the_frame() {
    let buffer = draw(40, 10, &chat_header(40, true, None));
    assert_eq!(row(&buffer, 0), "┌───────────────────┬──────────────────┐");
    assert_eq!(row(&buffer, 1), "│       CHAT        │     TERMINAL     │");
    assert_eq!(row(&buffer, 2), "└───────────────────┴──────────────────┘");
}

#[test]
fn the_selected_tab_is_outlined_in_the_accent() {
    let colors = Theme::cyber().colors;
    let focused = draw(40, 10, &chat_header(40, true, Some(1)));
    let active = focused[(1, 1)].style();
    assert_eq!(active.bg, Some(Color::Reset));
    assert_eq!(active.fg, Some(colors.text));
    assert!(!active.add_modifier.contains(Modifier::BOLD));
    // The first tab's frame, focused or not. The panel's far corner stays faint.
    assert_eq!(focused[(0, 0)].style().fg, Some(colors.success));
    assert_eq!(focused[(0, 1)].style().fg, Some(colors.success));
    assert_eq!(focused[(20, 1)].style().fg, Some(colors.success));
    assert_eq!(focused[(39, 0)].style().fg, Some(colors.faint));
    let hovered = focused[(25, 1)].style();
    assert_eq!(hovered.bg, Some(colors.surface_hover));
    assert_eq!(hovered.fg, Some(colors.muted));

    let unfocused = draw(40, 10, &chat_header(40, false, None));
    let active = unfocused[(1, 1)].style();
    assert_eq!(active.bg, Some(Color::Reset));
    assert_eq!(active.fg, Some(colors.text));
    assert!(!active.add_modifier.contains(Modifier::BOLD));
    assert_eq!(unfocused[(0, 0)].style().fg, Some(colors.success));
    let idle = unfocused[(25, 1)].style();
    assert_eq!(idle.bg, Some(Color::Reset));
    assert_eq!(idle.fg, Some(colors.muted));
}

#[test]
fn short_panels_get_the_tab_row_only() {
    let buffer = draw(40, 5, &chat_header(40, true, None));
    assert_eq!(row(&buffer, 0), "│       CHAT        │     TERMINAL     │");
    assert_eq!(split(Rect::new(0, 0, 40, 5), false).1.y, 1);
}

#[test]
fn hosted_bars_keep_only_their_frame_for_the_front_end() {
    let header = PanelHeader {
        hosted: true,
        ..chat_header(20, true, None)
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
        layout: ChatTab::layout(30),
        active: Some(ChatTab::Terminal),
        hovered: None,
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: true,
        hosted: true,
    };
    let chrome = tabs.chrome(Pane::Chat, area, bar);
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
    assert!(chrome.focused);
}

#[test]
fn hosted_titled_bars_tell_the_front_end_their_title_and_info() {
    let area = Rect::new(4, 1, 30, 12);
    let bar = Rect::new(4, 1, 30, 2);
    let titled = PanelHeader::<()> {
        layout: TabLayout::untabbed(30),
        active: None,
        hovered: None,
        title: Some(Title::Name("KERNEL")),
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: false,
        hosted: true,
    };
    let chrome = titled.chrome(Pane::Records, area, bar);
    assert!(!chrome.closable);
    assert!(
        PanelHeader {
            close: Some(false),
            ..titled
        }
        .chrome(Pane::Chat, area, bar)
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
        layout: TabLayout::untabbed(30),
        active: None,
        hovered: None,
        title: Some(title),
        info: None,
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: false,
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
        let chrome = header.chrome(Pane::Chat, area, bar);
        assert_eq!(chrome.title.as_deref(), Some(shown), "the desktop's");
    }
}

#[test]
fn untabbed_bars_show_the_title_and_shorten_the_info() {
    let header = |width| PanelHeader::<()> {
        layout: TabLayout::untabbed(width),
        active: None,
        hovered: None,
        title: Some(Title::Name("KERNEL")),
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: false,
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
        layout: TabLayout::with_info([0, 1], |i| LABELS[i], |i| &LABELS[i][..3], width),
        active: Some(0),
        hovered: None,
        title: None,
        info: Some(HeaderInfo::count(128, "RECORDS", Color::Gray)),
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: false,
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
        layout: TabLayout::untabbed(30),
        active: None,
        hovered: None,
        title: Some(Title::Name("RECORD #60")),
        info: Some(HeaderInfo::count(128, "LINES", Color::Gray)),
        close: Some(hovered),
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        focused: true,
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
        ..chat_header(tabs, true, None)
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

mod side;
