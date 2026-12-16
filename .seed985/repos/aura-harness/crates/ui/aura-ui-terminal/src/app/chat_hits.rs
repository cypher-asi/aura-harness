//! Clickable rows and copy buttons drawn in the chat.

use super::*;
use crate::components::CODE_COPY;

impl App {
    /// Record where activity rows were drawn: `rows` holds the chat line
    /// of each one, and `first_line` is the chat line at the top of the
    /// view.
    pub(crate) fn set_chat_layout(&mut self, rows: Vec<ToggleRow>, first_line: usize) {
        self.chat.toggle_rows = rows;
        self.chat.first_line = first_line;
    }

    /// The activity row at a screen cell, using the layout of the last frame.
    pub(super) fn toggle_row_at(&self, column: u16, row: u16) -> Option<ToggleRow> {
        let area = self
            .areas
            .chat_text
            .filter(|area| contains(Some(*area), column, row))?;
        let line = self.chat.first_line + usize::from(row - area.y);
        self.chat
            .toggle_rows
            .iter()
            .find(|r| r.line == line)
            .copied()
    }

    /// Record where the chat drew code blocks' copy buttons this frame.
    pub(crate) fn set_chat_code_copies(&mut self, hits: Vec<CodeCopyHit>) {
        self.chat.code_copy_hits = hits;
    }

    /// The code block copy button at a screen cell, using the last frame.
    /// A view over the chat hides the buttons.
    pub(super) fn code_copy_at(&self, column: u16, row: u16) -> Option<&CodeCopyHit> {
        if self.detail.view.is_some() {
            return None;
        }
        let area = self
            .areas
            .chat_text
            .filter(|area| contains(Some(*area), column, row))?;
        let line = self.chat.first_line + usize::from(row - area.y);
        let x = column - area.x;
        self.chat
            .code_copy_hits
            .iter()
            .find(|hit| hit.line == line && (hit.x..hit.x + hit.width).contains(&x))
    }

    /// Forget the copy buttons a menu or overlay was drawn over, so a click
    /// on what covers one does not copy.
    pub(crate) fn drop_covered_code_copies(&mut self, buffer: &Buffer) {
        let Some(area) = self.areas.chat_text else {
            self.chat.code_copy_hits.clear();
            return;
        };
        let first = self.chat.first_line;
        let hosted = self.host_icons();
        let copied = |line| self.copied_recently(CopyKey::ChatCode(line));
        let shown: Vec<String> = (self.chat.code_copy_hits.iter())
            .map(|hit| CODE_COPY.with_copied(copied(hit.line)).text(hosted))
            .collect();
        let mut shown = shown.into_iter();
        self.chat.code_copy_hits.retain(|hit| {
            let button = shown.next().unwrap_or_default();
            let Some(y) = hit
                .line
                .checked_sub(first)
                .and_then(|offset| u16::try_from(offset).ok())
                .map(|offset| area.y.saturating_add(offset))
            else {
                return false;
            };
            let x = area.x.saturating_add(hit.x);
            let drawn: String = (x..x.saturating_add(hit.width))
                .filter_map(|x| buffer.cell((x, y)).map(ratatui::buffer::Cell::symbol))
                .collect();
            drawn == button
        });
    }

    /// Copy what the copy button at a screen cell copies after the next
    /// frame, and show at once that it did. Returns whether there was a
    /// button there.
    pub(super) fn copy_code_at(&mut self, column: u16, row: u16) -> bool {
        let Some((line, text)) = self
            .code_copy_at(column, row)
            .map(|hit| (hit.line, hit.text.clone()))
        else {
            return false;
        };
        // A console gone since the frame copies nothing.
        if let Some((text, what)) = self.copy_text_of(&text) {
            self.select.copy_pending_text = Some(text);
            self.select.copy_label = Some(what.to_string());
            self.stamp_copied(CopyKey::ChatCode(line));
        }
        true
    }

    /// What a chat copy button copying `text` puts on the clipboard, and
    /// what that is for the notice; `None` for a boot console no longer
    /// in the chat.
    pub(super) fn copy_text_of(&self, text: &CopyText) -> Option<(String, &'static str)> {
        match text {
            CopyText::Code(code) => Some((code.to_string(), "the code")),
            CopyText::BootLog(id) => {
                let console = (self.messages.iter().rev())
                    .filter_map(|m| m.boot_console())
                    .find(|console| &console.id == id)?;
                Some((console.transcript(), "the boot log"))
            }
        }
    }

    /// Open or close the group of steps, the step, the records under a
    /// thought or the to-do checklist at screen `row`, or show a record.
    /// Returns whether anything was toggled.
    pub(super) fn toggle_activity_at(&mut self, column: u16, row: u16) -> bool {
        let Some(toggle) = self.toggle_row_at(column, row) else {
            return false;
        };
        let plan_fold = matches!(toggle.target, ToggleTarget::Plan(_)) && self.on_plan_fold(column);
        self.apply_toggle(toggle, plan_fold)
    }

    /// Do what a click on the row of `toggle` does; on a plan card's row,
    /// fold it when `plan_fold` (the click is on its chevron), else open
    /// its plan. Returns whether anything was toggled.
    pub(super) fn apply_toggle(&mut self, toggle: ToggleRow, plan_fold: bool) -> bool {
        match toggle.target {
            ToggleTarget::Group(id) => {
                self.chat.group_open.insert(id, !toggle.open);
            }
            ToggleTarget::Step(id) => {
                if self.open_tool_step(id) {
                    return true;
                }
                let Some(message) = self.messages.iter_mut().find(|m| m.version().0 == id) else {
                    return false;
                };
                let expanded = !message.is_expanded();
                message.set_expanded(expanded);
            }
            ToggleTarget::TurnRecords(started_ms) => self.show_turn_records(started_ms),
            ToggleTarget::StepRecords(id) => {
                self.chat.records_open.insert(id, !toggle.open);
            }
            ToggleTarget::Record(seq) => self.show_record_seq(seq),
            ToggleTarget::Thought(block) => return self.toggle_running_thought(block),
            ToggleTarget::RunningTool(block) => return self.toggle_running_tool(block),
            ToggleTarget::More(id, section) => {
                let Some(message) = self.messages.iter_mut().find(|m| m.version().0 == id) else {
                    return false;
                };
                message.show_more(section);
            }
            ToggleTarget::Plan(id) if plan_fold => return self.toggle_plan_card(id),
            ToggleTarget::Plan(id) => return self.open_plan_card(id),
        }
        true
    }
}
