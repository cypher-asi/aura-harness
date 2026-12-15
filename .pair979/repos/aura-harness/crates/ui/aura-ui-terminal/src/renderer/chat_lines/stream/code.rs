//! The code block a streaming reply is in the middle of, laid out a
//! line at a time.
//!
//! Laid out whole for each chunk, a block costs a frame more the longer
//! it gets, as every line of it is highlighted again from the top. So a
//! line is highlighted once a whole line that does not close the block
//! follows it, and its rows are kept; only the lines after, the reply's
//! last two at most, are drawn afresh.
//!
//! The block is drawn as [`super::super::content_lines`] draws its code
//! segment: the copy text and the rows are the lines past the empty ones
//! the block starts with. The block's last line draws no row when it is
//! empty, and keeps a carriage return it ends with; the others lose one,
//! as a newline follows them in the code. Which line is last is only
//! known once the line after it is whole.

use super::Laid;
use crate::components::GrowingCodeBlock;
use crate::renderer::segments::code_copy_hit;
use crate::Theme;
use ratatui::text::Line;

/// Whether `line`, without its newline, opens or closes a code block.
pub(super) fn is_fence(line: &str) -> bool {
    line.trim().starts_with("```")
}

/// The whole line `text` starts with, without its newline and with it,
/// when the line is a code block's fence.
pub(super) fn fence_line(text: &str) -> Option<(&str, &str)> {
    let whole = text.split_inclusive('\n').next()?;
    let line = whole.strip_suffix('\n')?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    is_fence(line).then_some((line, whole))
}

/// A code block a streaming reply opened and has not closed.
#[derive(Debug)]
pub(super) struct OpenCode {
    /// Where its lines start among the reply's: the blank row above it
    at: usize,
    block: GrowingCodeBlock,
    /// Its lines taken so far, as the copy button copies them
    code: String,
}

impl OpenCode {
    /// The block `fence`, a whole line without its newline, opens, drawn
    /// from the end of `laid` on.
    pub(super) fn open(fence: &str, laid: &mut Laid) -> Self {
        laid.lines.push(Line::from(""));
        Self {
            at: laid.lines.len() - 1,
            block: GrowingCodeBlock::new(fence.trim().trim_start_matches('`')),
            code: String::new(),
        }
    }

    /// Take each whole line `rest`, the reply past the block's lines taken
    /// so far, starts with that a whole line not closing the block
    /// follows. Returns the bytes taken, and where the line that closes
    /// the block ends, when `rest` has it whole.
    pub(super) fn take(&mut self, rest: &str, theme: &Theme) -> (usize, Option<usize>) {
        let mut taken = 0;
        let mut at = 0;
        let mut waiting = None;
        for whole in rest.split_inclusive('\n') {
            let Some(line) = whole.strip_suffix('\n') else {
                break;
            };
            let line = line.strip_suffix('\r').unwrap_or(line);
            if is_fence(line) {
                return (taken, Some(at + whole.len()));
            }
            if let Some(before) = waiting.replace(line) {
                self.push(before, theme);
                taken = at;
            }
            at += whole.len();
        }
        (taken, None)
    }

    /// Add `line`, which a newline follows in the code.
    fn push(&mut self, line: &str, theme: &Theme) {
        if self.code.is_empty() && line.is_empty() {
            return;
        }
        if !self.code.is_empty() {
            self.code.push('\n');
        }
        self.code.push_str(line);
        self.block
            .push_line(line.strip_suffix('\r').unwrap_or(line), theme);
    }

    /// Draw the block into `laid` from where it opened, with `after`, the
    /// reply past the lines taken (up to the line that closes the block,
    /// when it has one), and the blank row after it. Returns how many of
    /// `laid`'s lines the next draw keeps.
    pub(super) fn draw(
        &mut self,
        laid: &mut Laid,
        after: &str,
        ((width, hosted), theme): ((usize, bool), &Theme),
    ) -> usize {
        let mut code = String::with_capacity(self.code.len() + after.len() + 1);
        code.push_str(&self.code);
        let mut rows = Vec::new();
        for line in after.lines().take_while(|line| !is_fence(line)) {
            if code.is_empty() && line.is_empty() {
                continue;
            }
            if !code.is_empty() {
                code.push('\n');
            }
            code.push_str(line);
            rows.push(line);
        }
        let last = rows.pop().and_then(|line| line.lines().next());
        let mut rows: Vec<&str> = (rows.into_iter())
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        rows.extend(last);
        let top = self.at + 1;
        laid.codes.retain(|hit| hit.line != top);
        let button = (self.block).draw(
            &mut laid.lines,
            top,
            (&rows, (!code.is_empty()).then_some(hosted)),
            (theme, width),
        );
        let kept = top + self.block.kept();
        laid.lines.push(Line::from(""));
        laid.codes
            .extend(button.and_then(|button| code_copy_hit(top, button, &code)));
        kept
    }

    /// Lines highlighted so far, counting those drawn afresh each draw.
    #[cfg(test)]
    pub(super) const fn highlighted(&self) -> usize {
        self.block.highlighted()
    }
}
