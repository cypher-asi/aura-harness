//! The `records for this turn` fold under an open thinking step: its
//! chevron row, and when open the kernel records the turn wrote, one row
//! each, under the step's `│` rule.

use super::{body_indent, marker_text, truncate, Body, Marks, StepNumber, LABEL_COLUMN};
use crate::Theme;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

/// What the fold's row reads after its chevron.
const RECORDS_LABEL: &str = "records for this turn";

/// The fold's row under a thinking step numbered `number` (`None` for a
/// lone step): a chevron that says whether it is `open`, as a step's
/// does, then [`RECORDS_LABEL`].
pub(in crate::renderer) fn records_link(
    open: bool,
    number: Option<StepNumber>,
    marks: Marks<'_>,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let body = Body::new(body_indent(number), width);
    let chevron = Span::styled(
        marker_text(false, open, marks, theme),
        Style::default().fg(theme.colors.faint),
    );
    let label = Span::styled(RECORDS_LABEL, Style::default().fg(theme.colors.muted));
    Line::from(vec![body.rule(theme), chevron, label])
}

/// A row of the open fold under a thinking step numbered `number`: a
/// record, or a note of what is not listed, under the fold's label and
/// cut to fit `width`.
pub(in crate::renderer) fn records_row(
    text: &str,
    number: Option<StepNumber>,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let body = Body::new(body_indent(number), width);
    let fitted = truncate(text, body.width.saturating_sub(LABEL_COLUMN));
    body.line(
        format!("{}{fitted}", " ".repeat(LABEL_COLUMN)),
        Style::default().fg(theme.colors.muted),
        theme,
    )
}
