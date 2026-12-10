//! A pointer hit on a side panel, then what it does.
//!
//! The terminal finds the target from the cell under the pointer. A front
//! end that hit-tests in pixels calls the same actions with that target:
//! hover, press, release, drag, wheel and the row's menu. The wheel keeps
//! the fraction of a row, and commits whole rows.

use super::{App, CopyKey, HoverTarget, Pane, QueueLink};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// How many rows of wheel gesture are remembered before they are dropped.
const WHEEL_CAP: f32 = 10_000.0;

/// Which part of a row the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPart {
    /// The row itself.
    Row,
    /// A button on the row: a project's "+", an agent's archive.
    Button,
    /// A link in the row.
    Link,
}

/// What a hit on a side panel is, apart from the cell it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// A row of the open list.
    Item { index: usize, part: ItemPart },
    /// A tab in the panel's bar.
    Tab,
    /// A button of the panel's chrome, or a row that is not a list item.
    Chrome,
    /// A link, by its place among the panel's links.
    Link { index: usize },
}

/// A hit on a side panel: which panel, what was hit, and the cell it
/// resolves to so an action that still reads the cell can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelTarget {
    pub pane: Pane,
    pub kind: TargetKind,
    pub at: (u16, u16),
    hover: HoverTarget,
}

impl App {
    /// The side-panel hit at a screen cell, when the cell is on one.
    #[must_use]
    pub fn panel_target_at(&self, column: u16, row: u16) -> Option<PanelTarget> {
        let hover = self.hover_target(column, row)?;
        let pane = hover_pane(hover)?;
        Some(PanelTarget {
            pane,
            kind: kind_of(hover),
            at: (column, row),
            hover,
        })
    }

    /// Light what `target` is, as a move of the pointer onto it.
    pub fn panel_hover(&mut self, target: PanelTarget) {
        self.hover = Some(target.hover);
    }

    /// Light whatever is at a screen cell, a panel hit or anything else.
    pub(super) fn panel_hover_at(&mut self, column: u16, row: u16) {
        self.hover = self.hover_target(column, row);
    }

    /// Do what a press on `target` does. A drag that already took the
    /// press does not reach here.
    pub fn panel_press(&mut self, target: PanelTarget) {
        let (column, row) = target.at;
        match target.pane {
            Pane::Agents => self.act_agents(column, row),
            Pane::Records => self.act_records(column, row),
            Pane::Side => self.act_side(column, row),
            Pane::Chat => {}
        }
    }

    /// Press at a screen cell: on a panel hit, [`Self::panel_press`];
    /// otherwise the panel's own click, which is a no-op off a row.
    pub(super) fn panel_press_at(&mut self, pane: Pane, column: u16, row: u16) {
        if let Some(target) = self
            .panel_target_at(column, row)
            .filter(|hit| hit.pane == pane)
        {
            self.panel_press(target);
            return;
        }
        match pane {
            Pane::Agents => self.act_agents(column, row),
            Pane::Records => self.act_records(column, row),
            Pane::Side => self.act_side(column, row),
            Pane::Chat => {}
        }
    }

    /// Drag at a screen cell: a project, a channel, the flow, or the
    /// selection.
    pub fn panel_drag(&mut self, column: u16, row: u16) {
        self.drag_left(pointer(
            MouseEventKind::Drag(MouseButton::Left),
            column,
            row,
        ));
    }

    /// Release at a screen cell: drop a drag, or finish the selection.
    pub fn panel_release(&mut self, column: u16, row: u16) {
        self.release_left(pointer(MouseEventKind::Up(MouseButton::Left), column, row));
    }

    /// Scroll `pane` by `rows` rows, whole rows at a time. The fraction
    /// stays for the next gesture, and the list's highlight stays put.
    pub fn panel_wheel(&mut self, pane: Pane, rows: f32) {
        if !rows.is_finite() || rows == 0.0 {
            return;
        }
        if !self.wheel_keeps_selection(pane) {
            self.clear_selection();
        }
        let whole = bank(&mut self.host.wheel[pane_slot(pane)], rows);
        if whole != 0 {
            self.wheel_panel_rows(pane, whole);
        }
    }

    /// The menu a right click opens at a screen cell. Returns whether one
    /// opened.
    pub fn panel_menu(&mut self, column: u16, row: u16) -> bool {
        if self.on_notice(column, row) {
            return false;
        }
        match self.panel_at(column, row) {
            Some(Pane::Agents) => self.open_context_menu(column, row),
            Some(Pane::Side) => {
                self.open_channel_side_menu(column, row)
                    || self.open_row_menu(Pane::Side, column, row)
            }
            Some(Pane::Records) => self.open_row_menu(Pane::Records, column, row),
            Some(Pane::Chat) => self.open_chat_agent_menu(column, row),
            None => false,
        }
    }

    /// `buffer` with each hosted panel's rows replaced by its view, so a
    /// selection copies the view's text after those cells were left blank.
    pub(super) fn overlay_views(&self, buffer: &Buffer) -> Buffer {
        let Some(theme) = self.host.theme.as_ref().filter(|_| self.host.panels) else {
            return buffer.clone();
        };
        let mut out = buffer.clone();
        for view in &self.host.pane_views {
            paste_view(&mut out, view, theme);
        }
        out
    }
}

/// Add `rows` to `slot` and take the whole rows, leaving the fraction.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn bank(slot: &mut f32, rows: f32) -> isize {
    *slot = (*slot + rows).clamp(-WHEEL_CAP, WHEEL_CAP);
    let whole = slot.trunc() as isize;
    *slot -= whole as f32;
    whole
}

/// Where `pane`'s wheel fraction is kept.
const fn pane_slot(pane: Pane) -> usize {
    match pane {
        Pane::Agents => 0,
        Pane::Chat => 1,
        Pane::Records => 2,
        Pane::Side => 3,
    }
}

fn pointer(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    }
}

/// The panel `hover` belongs to, when it is a side panel and not the chat.
fn hover_pane(hover: HoverTarget) -> Option<Pane> {
    match hover {
        HoverTarget::AgentTab(_)
        | HoverTarget::ListSearch
        | HoverTarget::ProjectRow(_)
        | HoverTarget::AddToProject(_)
        | HoverTarget::ArchiveAgent(_)
        | HoverTarget::DefinitionRow(_)
        | HoverTarget::InstanceRow(_)
        | HoverTarget::ChannelRow(_)
        | HoverTarget::ChannelActive(_)
        | HoverTarget::BenchRow(_)
        | HoverTarget::ArchivedRow(_)
        | HoverTarget::ArchiveDay(_)
        | HoverTarget::IntegrationRow(_)
        | HoverTarget::WorkflowRow(_) => Some(Pane::Agents),
        HoverTarget::RecordTab(_)
        | HoverTarget::RecordRow(_)
        | HoverTarget::MemberRow(_)
        | HoverTarget::InboxRow(_)
        | HoverTarget::MemoryRow(_)
        | HoverTarget::MemoryBack => Some(Pane::Records),
        _ if is_side(hover) => Some(Pane::Side),
        _ => None,
    }
}

/// Whether `hover` is on the side panel.
const fn is_side(hover: HoverTarget) -> bool {
    matches!(
        hover,
        HoverTarget::SideTab(_)
            | HoverTarget::SideScope
            | HoverTarget::ExpandSide
            | HoverTarget::SideToggle
            | HoverTarget::SandboxRow(_)
            | HoverTarget::ProcessRow(_)
            | HoverTarget::HostButton(_)
            | HoverTarget::HostLink(_)
            | HoverTarget::TraceRow(_)
            | HoverTarget::TaskRow(_)
            | HoverTarget::RepoFilter(_)
            | HoverTarget::RepoRow(_)
            | HoverTarget::ChannelMemberRow(_)
            | HoverTarget::ChannelMemberCode(_)
            | HoverTarget::ChannelMemberName(_)
            | HoverTarget::ChannelHistoryRow(_)
            | HoverTarget::ChannelHistoryMerge(_)
            | HoverTarget::ChannelQueueLink(_)
            | HoverTarget::ChannelQueueRow(_)
            | HoverTarget::ChannelQueueDay(_)
            | HoverTarget::ChannelInfoHeading(_)
            | HoverTarget::ChannelInfoRepoLink
            | HoverTarget::ChannelInfoRepoEdit
            | HoverTarget::ChannelInfoRepoArrow
            | HoverTarget::CopyButton(CopyKey::ChannelInfo(_))
            | HoverTarget::ChannelQueueTime(_)
            | HoverTarget::WorkflowTab(_)
            | HoverTarget::WorkflowRun(_)
            | HoverTarget::WorkflowLink(_)
    )
}

/// What `hover` is, as a [`TargetKind`].
fn kind_of(hover: HoverTarget) -> TargetKind {
    if let Some(index) = row_index(hover) {
        return TargetKind::Item {
            index,
            part: ItemPart::Row,
        };
    }
    match hover {
        HoverTarget::AddToProject(index)
        | HoverTarget::ArchiveAgent(index)
        | HoverTarget::HostButton(index) => TargetKind::Item {
            index,
            part: ItemPart::Button,
        },
        HoverTarget::HostLink(index) | HoverTarget::WorkflowLink(index) => {
            TargetKind::Link { index }
        }
        HoverTarget::ChannelInfoRepoLink
        | HoverTarget::ChannelInfoRepoEdit
        | HoverTarget::ChannelInfoRepoArrow => TargetKind::Link { index: 0 },
        HoverTarget::ChannelQueueLink(link) => TargetKind::Link {
            index: link_index(link),
        },
        HoverTarget::AgentTab(_)
        | HoverTarget::RecordTab(_)
        | HoverTarget::SideTab(_)
        | HoverTarget::WorkflowTab(_) => TargetKind::Tab,
        _ => TargetKind::Chrome,
    }
}

/// The index of the row `hover` is on, when it lights a whole row.
const fn row_index(hover: HoverTarget) -> Option<usize> {
    match hover {
        HoverTarget::ProjectRow(index)
        | HoverTarget::DefinitionRow(index)
        | HoverTarget::InstanceRow(index)
        | HoverTarget::ChannelRow(index)
        | HoverTarget::ChannelActive(index)
        | HoverTarget::BenchRow(index)
        | HoverTarget::ArchivedRow(index)
        | HoverTarget::IntegrationRow(index)
        | HoverTarget::WorkflowRow(index)
        | HoverTarget::RecordRow(index)
        | HoverTarget::MemberRow(index)
        | HoverTarget::InboxRow(index)
        | HoverTarget::MemoryRow(index)
        | HoverTarget::SandboxRow(index)
        | HoverTarget::ProcessRow(index)
        | HoverTarget::TraceRow(index)
        | HoverTarget::TaskRow(index)
        | HoverTarget::RepoRow(index)
        | HoverTarget::ChannelMemberRow(index)
        | HoverTarget::ChannelMemberCode(index)
        | HoverTarget::ChannelMemberName(index)
        | HoverTarget::ChannelHistoryRow(index)
        | HoverTarget::ChannelHistoryMerge(index)
        | HoverTarget::ChannelQueueRow(index)
        | HoverTarget::ChannelQueueTime(index)
        | HoverTarget::WorkflowRun(index) => Some(index),
        _ => None,
    }
}

/// A queue link's place: an entry's own index, or where it sits among the
/// links that are not on an entry.
fn link_index(link: QueueLink) -> usize {
    match link {
        QueueLink::Entry(index, _) | QueueLink::Line(index) => index,
    }
}

/// Draw `view` over `out`'s rows, in `theme`.
fn paste_view(out: &mut Buffer, view: &crate::view::PaneView, theme: &crate::Theme) {
    let (drawn, _) = view.draw(out.area.width, theme);
    let rows = view.rows;
    let from = Rect { y: 0, ..rows };
    aura_ui_widgets::zui_look::cell_lines::paste(out, &drawn, from, (rows.x, rows.y));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RecordsTab;

    #[test]
    fn a_wheel_commits_whole_rows_and_keeps_the_fraction() {
        let mut slot = 0.0;
        assert_eq!(bank(&mut slot, 0.4), 0);
        assert_eq!(bank(&mut slot, 0.4), 0);
        assert_eq!(bank(&mut slot, 0.4), 1, "1.2 rows is one row, then 0.2");
        assert!((slot - 0.2).abs() < f32::EPSILON);
        assert_eq!(bank(&mut slot, -1.5), -1);
        assert!((slot - (-0.3)).abs() < f32::EPSILON);
    }

    #[test]
    fn a_project_button_is_the_rows_button() {
        let hover = HoverTarget::AddToProject(3);
        assert_eq!(hover_pane(hover), Some(Pane::Agents));
        assert_eq!(
            kind_of(hover),
            TargetKind::Item {
                index: 3,
                part: ItemPart::Button,
            }
        );
        assert_eq!(
            kind_of(HoverTarget::MemoryBack),
            TargetKind::Chrome,
            "going back is the panel's chrome"
        );
        assert_eq!(hover_pane(HoverTarget::Link(0)), None);
    }

    #[test]
    fn the_records_tabs_are_the_records_panel() {
        assert_eq!(
            hover_pane(HoverTarget::RecordTab(RecordsTab::Kernel)),
            Some(Pane::Records)
        );
    }
}
