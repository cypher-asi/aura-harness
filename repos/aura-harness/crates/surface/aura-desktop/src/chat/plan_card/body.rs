//! The body of an open plan card in the native chat: the plan's
//! overview, then its to-dos as the TASKS panel lists them, grouped
//! under a header per phase ([`PlanCard::groups`]).
//!
//! A to-do is drawn as a TASKS row is on the desktop: its mark
//! ([`TaskMark`], the status its call gave it) a built-in shape in the
//! two-cell icon column, a one-column mark centred across it as the grid
//! centres a glyph in a centred-icon run ([`RunKind::CentredIcon`]); its
//! words in the content face at the grid's font size, a cell tall a
//! line, in the list's first tier. The words are laid on their own in
//! the column right of the icon's, so a to-do that wraps starts every
//! further line where its first line's words start, not under its mark.
//! To-dos are a list item's gap apart (`theme::list_item_gap`), and the
//! list starts a full line under the overview.
//!
//! [`RunKind::CentredIcon`]: aura_ui_terminal::RunKind::CentredIcon

use crate::chat::block::Cursor;
use crate::chat::look::{plain, SANS};
use crate::geom::{Point, Rectangle, Size};
use crate::text::{Face, Family, RichLayout, RichMetrics};
use crate::theme;
use aura_ui_terminal::components::{PlanCard, PlanCardTodo, StatusIcon, TaskMark};
use aura_ui_terminal::design::{ICON_COLUMNS, ICON_GAP};
use ratatui::style::Color;
use std::sync::Arc;

/// A phase's header, and the card's title: the list's face, in bold.
pub(super) const HEADER: Face = Face {
    family: Family::Sans,
    bold: true,
    italic: false,
};

/// What an open card draws under its title, and where its body ends.
#[derive(Debug, Default)]
pub(super) struct PlanBody {
    /// Its texts and where each is written
    pub(super) texts: Vec<(Arc<RichLayout>, Point)>,
    /// Its to-dos' marks: the glyph, the cell it is drawn in, its color
    pub(super) marks: Vec<(char, Rectangle, [u8; 4])>,
    /// The card's bottom, under them
    pub(super) bottom: f32,
}

impl Cursor<'_, '_> {
    /// An open card's overview (part 2), then its phases' headers and
    /// to-dos (parts 3 on), one under the other from `at`, `width` wide.
    pub(super) fn plan_body(&mut self, card: &PlanCard, at: Point, width: f32) -> PlanBody {
        let (space, colors) = (self.pen.space, self.pen.colors);
        let mut body = PlanBody::default();
        let mut y = at.y;
        if !card.overview.is_empty() {
            let spans = [plain(&card.overview, SANS, colors.list_secondary)];
            let overview = self.lay(2, &spans, self.list_metrics(width));
            let height = overview.height;
            body.texts.push((overview, Point::new(at.x, y)));
            y += height + space.line;
        }
        let gap = theme::list_item_gap(space.cell_h);
        let mut part = 3;
        let mut last = None;
        for (index, group) in card.groups().into_iter().enumerate() {
            if let Some(phase) = group.phase {
                if index > 0 {
                    y += space.line / 2.0;
                }
                let spans = [plain(phase, HEADER, colors.list_primary)];
                let header = self.lay(part, &spans, self.list_metrics(width));
                part += 1;
                let height = header.height;
                body.texts.push((header, Point::new(at.x, y)));
                y += height + gap;
            }
            for todo in group.todos {
                let end = self.plan_todo(todo, part, Point::new(at.x, y), width, &mut body);
                part += 1;
                last = Some(end);
                y = end + gap;
            }
        }
        let end = last.unwrap_or(y - space.line);
        body.bottom = end.max(at.y) + space.line * 0.6;
        body
    }

    /// `todo` at `at`, part `part`, in a list `width` wide: its mark in
    /// the icon column and its words wrapped right of it, into `body`.
    /// Returns where it ends.
    fn plan_todo(
        &mut self,
        todo: &PlanCardTodo,
        part: usize,
        at: Point,
        width: f32,
        body: &mut PlanBody,
    ) -> f32 {
        let (space, colors) = (self.pen.space, self.pen.colors);
        let column = text_column(space.cell_w);
        let spans = [plain(&todo.content, SANS, colors.list_primary)];
        let words = self.lay(part, &spans, self.list_metrics(width - column));
        let end = at.y + words.height;
        body.texts.push((words, Point::new(at.x + column, at.y)));
        let mark = TaskMark::of_state(todo.state);
        if let Some(glyph) = mark.glyph().chars().next() {
            let centred = StatusIcon::new(mark.glyph(), Color::Reset)
                .hosted(true)
                .is_centred();
            let x = if centred { space.cell_w / 2.0 } else { 0.0 };
            let cell = Rectangle::new(
                Point::new(at.x + x, at.y),
                Size::new(space.cell_w, space.cell_h),
            );
            body.marks.push((glyph, cell, colors.mark(mark)));
        }
        end
    }

    /// A list's words wrapped to `width`: the grid's font size, a cell
    /// tall a line, as TASKS sets them.
    pub(super) fn list_metrics(&self, width: f32) -> RichMetrics {
        let space = self.pen.space;
        RichMetrics {
            size: space.mono.round(),
            line_height: space.cell_h,
            width: width.max(space.cell_w),
        }
    }
}

/// Pixels from a list row's icon column to its words, cells `cell_w`
/// wide: the icon column and the gap after it.
pub(super) fn text_column(cell_w: f32) -> f32 {
    let cells = u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap_or(u16::MAX);
    f32::from(cells) * cell_w
}
