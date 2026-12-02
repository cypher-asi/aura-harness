//! The agents panel's sections: one per list, stacked as an accordion.
//! One section is open at a time; the others fold to their heading row.
//! The headings of the sections above the open one stack at the top, the
//! open one's heading and list follow, and the headings after it pin to
//! the bottom of the panel, so every section stays one click away.
//!
//! ```text
//! ▸ CHANNELS                3
//! ▾ PROJECTS                5
//!   🗁  aura                +
//!      RUS200 · working   2m
//!   +  New project
//! ▸ AGENTS                 12
//! ▸ WORKFLOWS               0
//! ```
//!
//! A panel too short for every heading keeps the ones that fit, from
//! the top, and shows no list. Each heading is the shared
//! [`ListHeading`], with the section's count at its right end.

use crate::app::{AgentsTab, HoverTarget};
use crate::components::{ListHeading, ROW_INSET};
use crate::renderer::text::display_width;
use crate::{App, Theme};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// Where the sections go in a panel's body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SectionLayout {
    /// Each section's heading row, in [`AgentsTab::SECTIONS`]'s order; `None`
    /// for one with no room
    pub(super) headings: [Option<Rect>; AgentsTab::SECTIONS.len()],
    /// The open section's rows, under its heading; `None` when no row is
    /// left for them
    pub(super) body: Option<Rect>,
}

/// Lay the sections out in `inner`, the panel's body inside its border,
/// with `open` open.
pub(super) fn layout(inner: Rect, open: AgentsTab) -> SectionLayout {
    let count = AgentsTab::SECTIONS.len();
    let at = open.section_index();
    let row = |y: u16| Rect::new(inner.x, y, inner.width, 1);
    let mut headings = [None; AgentsTab::SECTIONS.len()];
    if usize::from(inner.height) <= count {
        for (k, slot) in headings.iter_mut().enumerate() {
            let k = u16::try_from(k).unwrap_or(u16::MAX);
            *slot = (k < inner.height).then(|| row(inner.y + k));
        }
        return SectionLayout {
            headings,
            body: None,
        };
    }
    let after = u16::try_from(count - 1 - at).unwrap_or(0);
    let top = u16::try_from(at + 1).unwrap_or(0);
    for (k, slot) in headings.iter_mut().enumerate() {
        let k16 = u16::try_from(k).unwrap_or(0);
        *slot = Some(if k <= at {
            row(inner.y + k16)
        } else {
            row(inner.bottom() - after + (k16 - top))
        });
    }
    let body = Rect {
        y: inner.y + top,
        height: inner.height - top - after,
        ..inner
    };
    SectionLayout {
        headings,
        body: Some(body),
    }
}

/// Draw a section's heading into `row`: the shared [`ListHeading`], a
/// foldable one (chevron and label, lit under the pointer, the chevron the
/// front end's when it draws `icons`), with the section's count in muted
/// at the right end.
pub(super) fn section_heading(
    buffer: &mut Buffer,
    row: Rect,
    (label, count, open): (&str, usize, bool),
    (hovered, icons): (bool, bool),
    theme: &Theme,
) {
    let heading = ListHeading::foldable(label, open)
        .with_hover(hovered)
        .with_icons(icons);
    let line = heading.title(usize::from(row.width), theme);
    buffer.set_line(row.x, row.y, &line, row.width);
    let count = count.to_string();
    let count_width = display_width(&count);
    let inset = u16::try_from(ROW_INSET).unwrap_or(1);
    let Some(x) = row
        .right()
        .checked_sub(inset + u16::try_from(count_width).unwrap_or(u16::MAX))
    else {
        return;
    };
    if x > row.x + row.width / 2 {
        let fill = buffer[(x, row.y)].bg;
        let style = Style::default().fg(theme.colors.muted).bg(fill);
        buffer.set_stringn(x, row.y, &count, count_width, style);
    }
}

/// Draw every section's heading, and record where they went for the
/// pointer.
pub(super) fn render_headings(
    buffer: &mut Buffer,
    sections: &SectionLayout,
    app: &mut App,
    theme: &Theme,
) {
    let open = app.agents_tab();
    for (tab, heading) in AgentsTab::SECTIONS.into_iter().zip(sections.headings) {
        let Some(row) = heading else { continue };
        let hovered = app.hover() == Some(HoverTarget::AgentTab(tab)) && tab != open;
        let shown = (tab.label(), app.section_count(tab), tab == open);
        section_heading(buffer, row, shown, (hovered, app.host_icons()), theme);
    }
    app.set_section_headings(sections.headings);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading_rows(layout: &SectionLayout) -> Vec<Option<u16>> {
        layout.headings.iter().map(|h| h.map(|r| r.y)).collect()
    }

    #[test]
    fn headings_above_the_open_one_stack_at_the_top_and_the_rest_at_the_bottom() {
        let inner = Rect::new(1, 10, 20, 20);
        let got = layout(inner, AgentsTab::Roster);
        // CHANNELS, PROJECTS and AGENTS at the top, the four after it at
        // the bottom.
        let rows: Vec<Option<u16>> = [10, 11, 12, 26, 27, 28, 29].map(Some).to_vec();
        assert_eq!(heading_rows(&got), rows);
        assert_eq!(got.body, Some(Rect::new(1, 13, 20, 13)));
    }

    #[test]
    fn the_last_section_open_has_every_heading_above_it() {
        let got = layout(Rect::new(0, 0, 20, 20), AgentsTab::Archive);
        assert_eq!(got.headings[6].map(|r| r.y), Some(6));
        assert_eq!(got.body, Some(Rect::new(0, 7, 20, 13)));
    }

    #[test]
    fn a_short_panel_keeps_the_headings_that_fit_and_no_list() {
        let got = layout(Rect::new(0, 0, 20, 5), AgentsTab::Projects);
        assert_eq!(got.body, None);
        assert_eq!(got.headings.iter().flatten().count(), 5);
    }

    #[test]
    fn a_heading_shows_its_chevron_label_and_count() {
        let theme = Theme::cyber();
        let row = Rect::new(0, 0, 20, 1);
        let mut buffer = Buffer::empty(row);
        section_heading(
            &mut buffer,
            row,
            ("AGENTS", 12, true),
            (false, false),
            &theme,
        );
        let text: String = (0..20).map(|x| buffer[(x, 0)].symbol()).collect();
        assert_eq!(text, " ▾  AGENTS       12 ");
    }
}
