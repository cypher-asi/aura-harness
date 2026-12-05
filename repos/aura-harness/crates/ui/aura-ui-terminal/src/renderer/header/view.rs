//! A header bar as zui nodes: its frame, tabs, info cell and buttons,
//! placed on the cells [`BarParts`] works out, drawn through the
//! chrome's [`Scene`].

use super::HOSTED_ICONS;
use super::{close_button, close_cell, ExpandButton, PanelHeader, ScopeButton, FRAMED_HEIGHT};
use crate::animation::AccentSpan;
use crate::components::{truncate_record_info, Button};
use crate::renderer::chrome::Scene;
use crate::renderer::tabs::{place_accent, place_outline, place_tabs};
use crate::renderer::text::display_width;
use crate::{TabStyle, Theme};
use ratatui::{layout::Rect, Frame};
use zui::{Node, State};

/// Draw `header` into `bar`, the area `split` gave it, its tabs' accent
/// where `accent` puts it.
pub(in crate::renderer) fn render_panel_header<T: Copy + PartialEq>(
    frame: &mut Frame,
    bar: Rect,
    header: &PanelHeader<'_, T>,
    accent: Option<AccentSpan>,
    theme: &Theme,
) {
    if bar.width < 2 || bar.height == 0 {
        return;
    }
    let mut scene = Scene::new(bar, theme);
    if header.hosted {
        // With the borders off the front end's bar sits on blank rows.
        if theme.panel_borders {
            place_hosted_frame(&mut scene, bar);
        }
        scene.draw(frame.buffer_mut());
        return;
    }
    let parts = BarParts::new(bar, header, theme.tab_style);
    place_frame(&mut scene, &parts, theme.panel_borders);
    place_tabs(
        &mut scene,
        (bar, parts.limit),
        &header.tabs,
        theme.tab_style,
    );
    place_scope_button(&mut scene, &parts);
    if let Some(accent) = accent {
        let tabs = (&header.tabs, accent);
        place_accent(&mut scene, (bar, parts.limit), tabs, theme.tab_style);
    }
    place_info_cell(&mut scene, &parts, header);
    place_buttons(&mut scene, &parts);
    scene.draw(frame.buffer_mut());
}

/// Where the parts of a bar fall.
struct BarParts {
    bar: Rect,
    framed: bool,
    /// The row with the labels
    middle: u16,
    /// The bar's last column
    last: u16,
    /// The column the tabs stop at
    limit: u16,
    dividers: Vec<u16>,
    close: Option<(bool, Rect)>,
    scope: Option<(ScopeButton, Rect)>,
    expand: Option<(ExpandButton, Rect)>,
}

impl BarParts {
    /// Where `header`'s parts fall in `bar`. Tabs drawn whole
    /// (`tab_style`) sit between dividers; otherwise only the buttons
    /// keep theirs.
    fn new<T: Copy>(bar: Rect, header: &PanelHeader<'_, T>, tab_style: TabStyle) -> Self {
        let framed = bar.height >= FRAMED_HEIGHT;
        let middle = if framed { bar.y + 1 } else { bar.y };
        let last = bar.width - 1;
        let close = header.close.zip(close_cell(bar));
        let scope = header.scope.and_then(|button| Some((button, button.cell?)));
        let expand = header
            .expand
            .and_then(|button| Some((button, button.cell?)));
        let tabs = &header.tabs;
        let icon_tab = tabs.icon_tab.and_then(|icon| icon.cell);
        let leads = tabs.lead_icons.iter().filter_map(|icon| icon.cell);
        // A tabbed bar's buttons each sit after a divider of their own, and
        // its tabs stop at the first of those.
        let button_dividers: Vec<u16> = if tabs.layout.cells.is_empty() {
            Vec::new()
        } else {
            leads
                .chain(
                    [
                        icon_tab,
                        scope.map(|(_, cell)| cell),
                        expand.map(|(_, cell)| cell),
                    ]
                    .into_iter()
                    .flatten(),
                )
                .map(|cell| cell.x.saturating_sub(bar.x).saturating_sub(1))
                .filter(|&column| column > 0 && column < last)
                .collect()
        };
        let limit = button_dividers.iter().copied().min().unwrap_or(last);
        let dividers: Vec<u16> = tabs
            .layout
            .cells
            .iter()
            .map(|cell| cell.start + cell.width)
            .filter(|&column| column < limit && tab_style.is_full())
            .chain(button_dividers.iter().copied())
            .collect();
        Self {
            bar,
            framed,
            middle,
            last,
            limit,
            dividers,
            close,
            scope,
            expand,
        }
    }
}

/// The frame round the bar, when framed, and its dividers from its top
/// to its bottom, joining it there. With the panels' borders off,
/// `outlined` false, only the dividers on the labels' row stay.
fn place_frame(scene: &mut Scene, parts: &BarParts, outlined: bool) {
    let BarParts {
        bar, ref dividers, ..
    } = *parts;
    let down = |x: u16| {
        if outlined {
            Rect::new(bar.x + x, bar.y, 1, bar.height.min(FRAMED_HEIGHT))
        } else {
            Rect::new(bar.x + x, parts.middle, 1, 1)
        }
    };
    if outlined {
        let height = if parts.framed { FRAMED_HEIGHT } else { 1 };
        let class = if parts.framed { "frame" } else { "frame-sides" };
        let frame = Rect { height, ..bar };
        scene.place(frame, Node::column().class(class));
    }
    for &column in dividers {
        scene.place(down(column), Node::column().class("divider"));
    }
}

/// The scope button: a button at rest or under the pointer while off,
/// lit like a shown tab while on.
fn place_scope_button(scene: &mut Scene, parts: &BarParts) {
    let Some((scope, cell)) = parts.scope else {
        return;
    };
    let button = scope.button();
    let text = button_text(cell, &button);
    if scope.on {
        let node = Node::text(text).class("tab").state(State::Selected, true);
        scene.place(cell, node);
        let start = cell.x.saturating_sub(parts.bar.x);
        place_outline(scene, parts.bar, (start, cell.width));
    } else {
        scene.place(cell, button_node(text, scope.hovered));
    }
}

/// The info cell, less the columns of the buttons beside it: it ends on
/// the first button's leading blank, so one blank is left before the
/// button's icon.
fn place_info_cell<T>(scene: &mut Scene, parts: &BarParts, header: &PanelHeader<'_, T>) {
    if let Some((start, width)) = header.tabs.layout.info {
        let buttons: u16 = [
            parts.close.map(|(_, cell)| cell),
            parts.expand.map(|(_, cell)| cell),
        ]
        .into_iter()
        .flatten()
        .map(|cell| cell.width)
        .sum();
        let width = width
            .min(parts.last - start)
            .saturating_sub(buttons.saturating_sub(1));
        let area = Rect::new(parts.bar.x + start, parts.middle, width, 1);
        place_info(scene, area, header);
    }
}

/// The close and expand buttons, each a button filling its cell.
fn place_buttons(scene: &mut Scene, parts: &BarParts) {
    if let Some((hovered, cell)) = parts.close {
        let text = button_text(cell, &close_button(hovered));
        scene.place(cell, button_node(text, hovered));
    }
    if let Some((expand, cell)) = parts.expand {
        let text = button_text(cell, &expand.button());
        scene.place(cell, button_node(text, expand.hovered));
    }
}

/// A bar's button: its text centred in its cell, lit under the pointer.
fn button_node(text: String, hovered: bool) -> Node {
    Node::text(text)
        .class("bar-button")
        .state(State::Hover, hovered)
}

/// What `button` shows in `cell`: its text, padding and all, in a cell
/// as wide as it; just its content in a tight cell of a narrow bar
/// ([`super::bar_end`]); cut to the cell.
fn button_text(cell: Rect, button: &Button) -> String {
    let text = if usize::from(cell.width) >= button.width() {
        button.text(HOSTED_ICONS)
    } else {
        button.content_text(HOSTED_ICONS)
    };
    truncate_record_info(&text, usize::from(cell.width))
}

/// The frame of a bar the front end draws: its top and sides, open at
/// the bottom for the body's top border to close.
fn place_hosted_frame(scene: &mut Scene, bar: Rect) {
    let class = if bar.height > 1 {
        "frame-open-bottom"
    } else {
        "frame-sides"
    };
    scene.place(bar, Node::column().class(class));
}

/// The info cell: the title on the left and the info on the right when
/// there is a title, otherwise the info centred, or on the right beside
/// tabs. The info shortens, then drops, before the title is cut.
fn place_info<T>(scene: &mut Scene, area: Rect, header: &PanelHeader<'_, T>) {
    let room = usize::from(area.width);
    let Some(title) = header.title else {
        if let Some(info) = &header.info {
            let tint = scene.color(info.color);
            if header.tabs.layout.cells.is_empty() {
                let text = [&info.text, &info.short]
                    .into_iter()
                    .find(|text| display_width(text) + 2 <= room)
                    .unwrap_or(&info.short);
                let text = truncate_record_info(text, room);
                let node = Node::text(text).class("bar-info").variant("center");
                scene.place(area, node.tint(tint));
            } else if let Some(text) = [&info.text, &info.short]
                .into_iter()
                .find(|text| display_width(text) + 2 <= room)
            {
                // Where an untabbed bar has it, a space in from the border.
                place_right(scene, area, text, tint);
            }
        }
        return;
    };
    let title = truncate_record_info(&title.shown(), room.saturating_sub(2));
    let width = u16::try_from(display_width(&title)).unwrap_or(u16::MAX);
    let at = Rect::new(area.x + 1, area.y, width, 1);
    scene.place(at, Node::text(title.clone()).class("bar-title"));
    let left = display_width(&title) + 1;
    let Some(info) = &header.info else {
        return;
    };
    let fits = |text: &str| left + 1 + display_width(text) < room;
    if let Some(text) = [&info.text, &info.short]
        .into_iter()
        .find(|text| fits(text))
    {
        let tint = scene.color(info.color);
        place_right(scene, area, text, tint);
    }
}

/// `text` in `tint` ending a blank in from the right of `area`.
fn place_right(scene: &mut Scene, area: Rect, text: &str, tint: zui::Color) {
    let width = u16::try_from(display_width(text)).unwrap_or(u16::MAX);
    let at = Rect::new(
        (area.x + area.width).saturating_sub(width + 1),
        area.y,
        width,
        1,
    );
    scene.place(at, Node::text(text).class("bar-info").tint(tint));
}
