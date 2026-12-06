use super::*;
use aura_ui_terminal::{ChatTab, RecordsTab, SidePanelTab};
use ratatui::style::Color as TermColor;

fn pane(which: Pane, area: Rect, tabs: Vec<PaneTab>) -> PaneChrome {
    PaneChrome {
        pane: which,
        area,
        bar: Rect::new(area.x, area.y, area.width, 2),
        active: tabs.first().copied(),
        accent: None,
        tabs,
        icon_tab: None,
        lead_icon_tabs: Vec::new(),
        title: None,
        info: None,
        info_short: None,
        info_color: TermColor::Reset,
        closable: false,
        expand: None,
        scope: None,
        title_style: aura_ui_terminal::TitleStyle::Boxed,
        plan: false,
        end: aura_ui_terminal::BarEnd::Shown,
    }
}

fn chat_tabs() -> Vec<PaneTab> {
    vec![
        PaneTab::Chat(ChatTab::Chat),
        PaneTab::Chat(ChatTab::Terminal),
    ]
}

fn model(panes: Vec<PaneChrome>) -> Model {
    Model {
        panes,
        covered: false,
        origin: Point::new(6.0, 6.0),
        metrics: Metrics::new(14.0),
        palette: Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber")),
    }
}

fn four_panes() -> Model {
    let mut records = pane(Pane::Records, Rect::new(100, 0, 40, 20), Vec::new());
    records.title = Some("KERNEL".into());
    records.info = Some("12 records".into());
    model(vec![
        pane(
            Pane::Agents,
            Rect::new(0, 0, 30, 40),
            vec![PaneTab::Side(SidePanelTab::Trace)],
        ),
        pane(Pane::Chat, Rect::new(30, 0, 70, 40), chat_tabs()),
        records,
        pane(
            Pane::Side,
            Rect::new(100, 20, 40, 20),
            vec![PaneTab::Side(SidePanelTab::Trace)],
        ),
    ])
}

#[test]
fn tabs_are_packed_left_and_as_wide_as_their_labels() {
    let layout = Layout::of(&four_panes());
    let chat = &layout.bars[1];
    assert_eq!(chat.pane, Pane::Chat);
    let [first, second] = [&chat.tabs.labels[0], &chat.tabs.labels[1]];
    assert!(first.rect.x > chat.rect.x && first.rect.x < chat.rect.x + 12.0);
    assert!(second.rect.x > first.rect.x + first.rect.width);
    assert!(second.rect.x < first.rect.x + first.rect.width + 6.0);
    let widths = [first.rect.width, second.rect.width];
    assert!(widths[1] > widths[0], "TERMINAL is longer than CHAT");
    assert!(first.rect.y > chat.rect.y);
    assert!(first.rect.y + first.rect.height < chat.rect.y + chat.rect.height);
}

#[test]
fn untabbed_panels_show_a_title_box_and_their_info() {
    let layout = Layout::of(&four_panes());
    let records = &layout.bars[2];
    assert!(records.tabs.labels.is_empty());
    let title = records.title.as_ref().expect("room for the title");
    assert_eq!(title.text, "KERNEL");
    let info = records.info.as_ref().expect("room for the info");
    assert_eq!(info.text, "12 records");
    assert!(info.end.x <= records.rect.x + records.rect.width);
}

#[test]
fn the_kernel_bar_has_its_tabs_and_the_policy_info() {
    let tabs = vec![
        PaneTab::Records(RecordsTab::Kernel),
        PaneTab::Records(RecordsTab::Members),
        PaneTab::Records(RecordsTab::Policies),
        PaneTab::Records(RecordsTab::Inbox),
    ];
    let mut records = pane(Pane::Records, Rect::new(100, 0, 50, 20), tabs);
    records.active = Some(PaneTab::Records(RecordsTab::Policies));
    records.info = Some("AGENT/ASK".into());
    let layout = Layout::of(&model(vec![records]));
    let bar = &layout.bars[0];
    let tabs: Vec<PaneTab> = bar.tabs.labels.iter().map(|label| label.tab).collect();
    assert_eq!(
        tabs,
        [
            PaneTab::Records(RecordsTab::Kernel),
            PaneTab::Records(RecordsTab::Members),
            PaneTab::Records(RecordsTab::Policies),
            PaneTab::Records(RecordsTab::Inbox),
        ]
    );
    assert_eq!(bar.tabs.labels[1].text, "MEMBERS");
    assert_eq!(bar.tabs.labels[2].text, "POLICIES");
    assert_eq!(bar.tabs.labels[3].text, "INBOX");
    let info = bar.info.as_ref().expect("room for the policy");
    assert_eq!(info.text, "AGENT/ASK");
    assert!(info.end.x > bar.tabs.labels[3].rect.x + bar.tabs.labels[3].rect.width);
}

#[test]
fn narrow_bars_fall_back_to_short_labels_and_drop_what_still_does_not_fit() {
    let mut narrow = pane(Pane::Chat, Rect::new(0, 0, 14, 20), chat_tabs());
    narrow.info = Some("a long info text".into());
    narrow.info_short = Some("info".into());
    let layout = Layout::of(&model(vec![narrow]));
    let bar = &layout.bars[0];
    let labels: Vec<&str> = bar.tabs.labels.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        labels,
        [ChatTab::Chat.short_label(), ChatTab::Terminal.short_label()]
    );
    assert!(bar.info.is_none(), "{:?}", bar.info);
}

#[test]
fn the_pointer_hits_tabs_bars_and_dividers() {
    let mut chrome = Chrome::default();
    chrome.update(four_panes(), None);
    let terminal = PaneTab::Chat(ChatTab::Terminal);
    let at = chrome.spot(terminal).expect("drawn");
    assert_eq!(chrome.layout.hit(at), Some(Hit::Tab(terminal)));
    let bar = &chrome.layout.bars[1].rect;
    let empty = Point::new(bar.x + bar.width - 20.0, bar.center_y());
    assert_eq!(chrome.layout.hit(empty), Some(Hit::Bar(Pane::Chat)));
    for divider in [Divider::Agents, Divider::Right, Divider::Records] {
        let at = chrome.band(divider).expect("between two panels");
        assert_eq!(chrome.layout.hit(at), Some(Hit::Divider(divider)));
    }
    // The borders the agents and chat panels draw their scrollbars on
    // are theirs, not the dividers'.
    let cell = chrome.model.as_ref().expect("shown").metrics.cell;
    let on_cell = |col: f32, row: f32| Point::new(6.0 + col * cell.width, 6.0 + row * cell.height);
    assert_eq!(
        chrome.layout.hit(on_cell(99.5, 10.5)),
        None,
        "chat's border"
    );
    assert_eq!(
        chrome.layout.hit(on_cell(29.5, 10.5)),
        None,
        "agents' border"
    );
    let right = chrome.layout.hit(on_cell(100.5, 10.5));
    assert_eq!(right, Some(Hit::Divider(Divider::Right)));
    chrome.point(Some(at));
    assert_eq!(chrome.hover(), Some(Hit::Tab(terminal)));
}

#[test]
fn closable_bars_end_in_a_close_box_left_of_the_info() {
    let mut model = four_panes();
    let chat = &mut model.panes[1];
    chat.tabs.clear();
    chat.title = Some("RECORD #60".into());
    chat.info = Some("POLICY".into());
    chat.closable = true;
    let layout = Layout::of(&model);
    let bar = &layout.bars[1];
    let close = bar.close.expect("room for the close box");
    assert!(close.x + close.width <= bar.rect.x + bar.rect.width);
    let info = bar.info.as_ref().expect("room for the info");
    assert!(info.end.x < close.x);
    let middle = Point::new(close.center_x(), close.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Close(Pane::Chat)));
    assert!(Layout::of(&four_panes()).bars[1].close.is_none());
}

#[test]
fn expandable_bars_end_in_an_expand_box_left_of_any_close_box() {
    let mut model = four_panes();
    model.panes[1].expand = Some(false);
    let layout = Layout::of(&model);
    let bar = &layout.bars[1];
    let (expand, expanded) = bar.expand.expect("room for the expand box");
    assert!(!expanded);
    assert!(expand.x + expand.width <= bar.rect.x + bar.rect.width);
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < expand.x);
    let middle = Point::new(expand.center_x(), expand.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Expand(Pane::Chat)));
    assert!(Layout::of(&four_panes()).bars[1].expand.is_none());

    let chat = &mut model.panes[1];
    chat.tabs.clear();
    chat.title = Some("RECORD #60".into());
    chat.closable = true;
    chat.expand = Some(true);
    let layout = Layout::of(&model);
    let bar = &layout.bars[1];
    let close = bar.close.expect("room for the close box");
    let (expand, expanded) = bar.expand.expect("room for the expand box");
    assert!(expanded);
    assert!(expand.x + expand.width < close.x);
    let middle = Point::new(expand.center_x(), expand.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Expand(Pane::Chat)));
}

#[test]
fn scoped_bars_end_in_a_star_box_after_their_tabs() {
    let mut model = four_panes();
    model.panes[3].scope = Some(true);
    let layout = Layout::of(&model);
    let bar = &layout.bars[3];
    assert_eq!(bar.pane, Pane::Side);
    let (scope, on) = bar.scope.expect("room for the * box");
    assert!(on);
    assert!(scope.width >= scope.height, "at least square: {scope:?}");
    assert!(scope.x + scope.width <= bar.rect.x + bar.rect.width);
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < scope.x);
    let middle = Point::new(scope.center_x(), scope.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Scope(Pane::Side)));
    assert!(Layout::of(&four_panes()).bars[3].scope.is_none());
}

#[test]
fn an_icon_box_has_no_edge_and_is_filled_only_under_the_pointer() {
    let palette = four_panes().palette;
    let rect = Rectangle::new(Point::new(10.0, 4.0), crate::geom::Size::new(23.0, 23.0));
    let drawn = |lit| {
        let mut out = Vec::new();
        let ink = quads::icon_box(&mut out, rect, lit, &palette);
        let colors: Vec<[u8; 4]> = out.iter().map(|quad| quad.color).collect();
        (colors, ink)
    };
    let rgba = crate::geom::rgba;
    assert_eq!(drawn((true, false)).1, rgba(palette.accent));
    assert_eq!(drawn((true, true)).1, rgba(palette.accent));
    assert_eq!(drawn((false, false)).1, rgba(palette.muted));
    let (colors, ink) = drawn((false, true));
    assert_eq!(ink, rgba(palette.fg));
    assert_eq!(colors[0], rgba(palette.hover), "one fill, then the icon");
    for lit in [(true, false), (true, true), (false, false)] {
        let (colors, _) = drawn(lit);
        assert!(!colors.contains(&rgba(palette.hover)), "no fill: {lit:?}");
    }
}

#[test]
fn the_side_bar_ends_in_a_star_box_then_an_expand_box() {
    let mut model = four_panes();
    model.panes[3].scope = Some(false);
    model.panes[3].expand = Some(false);
    let layout = Layout::of(&model);
    let bar = &layout.bars[3];
    let (scope, on) = bar.scope.expect("room for the * box");
    let (expand, expanded) = bar.expand.expect("room for the expand box");
    assert!(!on && !expanded);
    assert!(scope.x + scope.width < expand.x, "{scope:?} {expand:?}");
    assert!(expand.x + expand.width <= bar.rect.x + bar.rect.width);
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < scope.x);
    let hit = |rect: Rectangle| layout.hit(Point::new(rect.center_x(), rect.center_y()));
    assert_eq!(hit(scope), Some(Hit::Scope(Pane::Side)));
    assert_eq!(hit(expand), Some(Hit::Expand(Pane::Side)));
}

#[test]
fn hosts_icon_is_a_square_tab_box_left_of_the_star_box() {
    let host = PaneTab::Side(SidePanelTab::Host);
    let mut model = four_panes();
    model.panes[3].scope = Some(false);
    model.panes[3].expand = Some(false);
    model.panes[3].icon_tab = Some(host);
    let layout = Layout::of(&model);
    let bar = &layout.bars[3];
    let (icon, tab) = bar.tabs.icon.expect("room for the icon box");
    assert_eq!(tab, host);
    assert!(
        (icon.width - icon.height).abs() < f32::EPSILON,
        "square: {icon:?}"
    );
    let (scope, _) = bar.scope.expect("room for the * box");
    assert!(icon.x + icon.width < scope.x, "{icon:?} {scope:?}");
    let last = bar.tabs.labels.last().expect("the tabs are drawn");
    assert!(last.rect.x + last.rect.width < icon.x);
    assert!(
        bar.tabs.labels.iter().all(|label| label.tab != host),
        "it has no label's box"
    );
    let middle = Point::new(icon.center_x(), icon.center_y());
    assert_eq!(layout.hit(middle), Some(Hit::Tab(host)));

    let mut chrome = Chrome::default();
    chrome.update(model, None);
    assert_eq!(chrome.spot(host), Some(middle));
}

#[test]
fn dragging_a_divider_moves_its_share() {
    let mut chrome = Chrome::default();
    let model = four_panes();
    let cell = model.metrics.cell;
    let (x, y) = (model.origin.x, model.origin.y);
    chrome.update(model, None);
    let splits = PaneSplits::default();

    let to = |col: f32, row: f32| Point::new(x + col * cell.width, y + row * cell.height);
    // The bands' middles are on the borders beside the chat, half a
    // cell past the edges they move.
    let moved = chrome.drag(Divider::Agents, to(14.5, 5.0), splits);
    assert!((moved.agents.expect("set") - 0.1).abs() < 1e-4, "{moved:?}");
    assert_eq!(moved.right, None);

    let moved = chrome.drag(Divider::Right, to(126.5, 5.0), splits);
    assert!((moved.right.expect("set") - 0.1).abs() < 1e-4, "{moved:?}");

    let moved = chrome.drag(Divider::Records, to(110.0, 10.0), splits);
    assert!(
        (moved.records.expect("set") - 0.25).abs() < 1e-4,
        "{moved:?}"
    );

    let past = chrome.drag(Divider::Agents, to(-50.0, 5.0), splits);
    assert_eq!(past.agents, Some(0.0));
}

#[test]
fn covered_bars_are_left_to_what_covers_them() {
    let Model { panes, palette, .. } = four_panes();
    let at = (Point::default(), Metrics::new(14.0), palette);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 140, 40));
    let model = Model::new(&panes, &buffer, at);
    assert_eq!(model.panes.len(), 4);
    assert!(!model.covered);
    assert_eq!(Layout::of(&model).bands.len(), 3);

    buffer.set_string(50, 1, "Approve?", ratatui::style::Style::default());
    let model = Model::new(&panes, &buffer, at);
    let left: Vec<Pane> = model.panes.iter().map(|p| p.pane).collect();
    assert_eq!(left, [Pane::Agents, Pane::Records, Pane::Side]);
    assert!(model.covered);
    assert!(Layout::of(&model).bands.is_empty());
}

#[test]
fn a_dialogs_backdrop_covers_the_bars() {
    let Model { panes, palette, .. } = four_panes();
    let at = (Point::default(), Metrics::new(14.0), palette);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 140, 40));
    assert_eq!(Model::new(&panes, &buffer, at).panes.len(), 4);

    // The backdrop leaves every cell blank, but painted the background.
    let area = buffer.area;
    aura_ui_terminal::components::backdrop(&mut buffer, area, &aura_ui_terminal::Theme::cyber());
    let model = Model::new(&panes, &buffer, at);
    assert!(model.panes.is_empty(), "{:?}", model.panes);
    assert!(model.covered);
    assert!(Layout::of(&model).bands.is_empty());
}

/// The quads `model`'s bars draw.
fn bar_quads(model: Model) -> (Chrome, crate::scene::Layers) {
    use crate::text::TextSystem;
    let mut chrome = Chrome::default();
    chrome.update(model, None);
    let (mut text, mut out) = (TextSystem::new(), crate::scene::Layers::default());
    chrome.quads(&mut text, &mut out, 0.0);
    (chrome, out)
}

/// Checks a Carbon icon, a mask quad, is drawn centred in the tab box
/// `rect`, across and down, to a pixel and a half.
fn assert_icon_centred(out: &crate::scene::Layers, rect: Rectangle) {
    use crate::scene::{Fill, Quad};
    let inside = |q: &&Quad| rect.contains(Point::new(q.x as f32, q.y as f32));
    let icon = out
        .under
        .iter()
        .filter(|q| q.fill == Fill::Mask)
        .find(inside);
    let icon = icon.unwrap_or_else(|| panic!("an icon in {rect:?}"));
    let centre = Point::new(
        icon.x as f32 + icon.w as f32 / 2.0,
        icon.y as f32 + icon.h as f32 / 2.0,
    );
    assert!(
        (centre.x - rect.center_x()).abs() <= 1.5,
        "{icon:?} {rect:?}"
    );
    assert!(
        (centre.y - rect.center_y()).abs() <= 1.5,
        "{icon:?} {rect:?}"
    );
}

#[test]
fn hosts_icon_tab_holds_carbons_icon_in_its_middle() {
    let mut model = four_panes();
    model.panes[3].icon_tab = Some(PaneTab::Side(SidePanelTab::Host));
    let (chrome, out) = bar_quads(model);
    let (rect, _) = chrome.layout.bars[3]
        .tabs
        .icon
        .expect("room for HOST's box");
    assert_icon_centred(&out, rect);
}

mod agents_bar;
mod bar_end;
mod chat_header;
mod golden;
mod icon_buttons;
mod side_bar;
