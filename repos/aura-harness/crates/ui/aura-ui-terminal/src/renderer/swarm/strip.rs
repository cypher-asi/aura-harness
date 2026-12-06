//! SWARM's strip: `List` and `Graph`, drawn with the tabs component (see
//! `renderer::tabs`) as REPO's filters are, the view shown lit as a shown
//! tab is and the one under the pointer shaded. While the graph is larger
//! than the panel, the strip's right end says how to see the rest.

use crate::app::tab_bar::{TabCell, TabFit, TabLayout};
use crate::app::{HoverTarget, SwarmView};
use crate::renderer::tabs::{draw_tabs, Tabs};
use crate::view::{BodyView, ListRow, ListView, PaneView};
use crate::{App, ChatTab, PaneTab, Theme};
use ratatui::text::{Line, Span};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

/// What the strip says while the graph overflows the panel.
pub(super) const PAN_HINT: &str = "drag or scroll to pan";

/// Draw the strip into the one-row `strip` of the panel bordered by
/// `area`, record where each chip went, and hand the row to a front end
/// that draws the panels' lists.
pub(super) fn render_strip(
    frame: &mut Frame,
    area: Rect,
    strip: Rect,
    app: &mut App,
    theme: &Theme,
) {
    if strip.height == 0 {
        return;
    }
    let hovered = match app.hover() {
        Some(HoverTarget::SwarmView(view)) => Some(view),
        _ => None,
    };
    let (cells, chips) = chips(strip);
    let end = cells.last().map_or(0, |cell| cell.start + cell.width);
    let layout = TabLayout {
        fit: TabFit::Padded,
        cells,
        info: None,
    };
    let tabs = Tabs::new(layout, Some(app.swarm_view()), hovered);
    let buf = frame.buffer_mut();
    draw_tabs(buf, strip, strip.width, &tabs, theme);
    let shows_graph = app.swarm_view() == SwarmView::Graph;
    if shows_graph && app.swarm_graph().overflows() {
        draw_hint(buf, strip, end, theme);
    }
    app.set_swarm_strip(chips);
    let line = row_of(frame.buffer_mut(), strip);
    app.flat_band(area, strip);
    app.show_pane_view(PaneView {
        tab: PaneTab::Chat(ChatTab::Swarm),
        panel: area,
        rows: strip,
        pinned: None,
        body: BodyView::List(Box::new(ListView {
            rows: vec![ListRow::Lines(vec![line])],
            ..ListView::default()
        })),
    });
}

/// The chips' cells, from the strip's left edge, and where each is on
/// screen: each label with a blank on each side.
fn chips(strip: Rect) -> (Vec<TabCell<SwarmView>>, Vec<(Rect, SwarmView)>) {
    let mut start = 0u16;
    let mut cells = Vec::new();
    let mut chips = Vec::new();
    for view in SwarmView::ALL {
        let label = view.label();
        let width = u16::try_from(label.len() + 2)
            .unwrap_or(u16::MAX)
            .min(strip.width.saturating_sub(start));
        if width == 0 {
            break;
        }
        cells.push(TabCell {
            tab: view,
            label,
            start,
            width,
        });
        chips.push((Rect::new(strip.x + start, strip.y, width, 1), view));
        start += width;
    }
    (cells, chips)
}

/// [`PAN_HINT`] at the strip's right end, when it fits after the chips
/// that end `end` columns in.
fn draw_hint(buf: &mut Buffer, strip: Rect, end: u16, theme: &Theme) {
    let width = u16::try_from(PAN_HINT.chars().count()).unwrap_or(u16::MAX);
    // A blank after the chips and one before the border.
    if end.saturating_add(width).saturating_add(2) > strip.width {
        return;
    }
    let x = strip.right().saturating_sub(width + 1);
    let hint = Style::default().fg(theme.colors.muted);
    aura_ui_widgets::zui_look::cell_lines::write(buf, (x, strip.y), PAN_HINT, u16::MAX, hint);
}

/// The strip's row as it was just drawn, one span per cell.
fn row_of(buf: &Buffer, strip: Rect) -> Line<'static> {
    let spans = (strip.x..strip.right())
        .map(|x| {
            let cell = &buf[(x, strip.y)];
            Span::styled(cell.symbol().to_string(), cell.style())
        })
        .collect::<Vec<_>>();
    Line::from(spans)
}
