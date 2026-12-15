//! Laying a menu's rows into the columns the menu really got: the
//! comfortable spacing when it fits, the tight one when the screen is too
//! narrow, and a label cut with `…` only when even that does not fit.
//!
//! The spacing is picked once for the whole menu, so its labels stay
//! lined up. Every line comes out exactly the inside width, so the
//! highlight runs border to border.

#[cfg(test)]
use super::look::MIN_WIDTH;
use super::look::{MARK_GAP, MARK_WIDTH, PAD, TIGHT_MARK_GAP, TIGHT_PAD};
use super::MenuRow;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The blank a menu's rows keep: beside the frame and before the mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Spacing {
    /// Blank columns each side of a row's words
    pub(super) pad: usize,
    /// Least blank columns between a label and the submenu mark
    pub(super) mark_gap: usize,
}

impl Spacing {
    /// [`PAD`] and [`MARK_GAP`].
    pub(super) const COMFORTABLE: Self = Self {
        pad: PAD,
        mark_gap: MARK_GAP,
    };
    /// [`TIGHT_PAD`] and [`TIGHT_MARK_GAP`].
    pub(super) const TIGHT: Self = Self {
        pad: TIGHT_PAD,
        mark_gap: TIGHT_MARK_GAP,
    };

    /// Columns inside the frame the widest of `rows` takes at this
    /// spacing, padding included.
    fn widest(self, rows: &[MenuRow]) -> usize {
        let words = rows.iter().map(|row| self.words(row)).max().unwrap_or(0);
        words + 2 * self.pad
    }

    /// Columns `row`'s words take, the mark and its gap included.
    fn words(self, row: &MenuRow) -> usize {
        let mark = if row.opens_submenu {
            self.mark_gap + MARK_WIDTH
        } else {
            0
        };
        row.label.width() + row.detail.width() + mark
    }
}

/// Columns inside the frame the widest of `rows` takes at the comfortable
/// spacing.
pub(super) fn widest_inner(rows: &[MenuRow]) -> usize {
    Spacing::COMFORTABLE.widest(rows)
}

/// Columns inside the frame a menu of `rows` asks for: the widest row at
/// the comfortable spacing, at least [`MIN_WIDTH`], as zui lays the box
/// out on a screen with the room (`layout::box_size`).
#[cfg(test)]
pub(super) fn natural_inner(rows: &[MenuRow]) -> usize {
    widest_inner(rows).max(MIN_WIDTH)
}

/// The spacing a menu of `rows` gets `inner` columns inside its frame:
/// comfortable when its widest row fits so, else tight.
pub(super) fn spacing(rows: &[MenuRow], inner: usize) -> Spacing {
    if Spacing::COMFORTABLE.widest(rows) <= inner {
        Spacing::COMFORTABLE
    } else {
        Spacing::TIGHT
    }
}

/// `row` laid into `inner` columns at `spacing`, `mark` its submenu mark:
/// the padding and label, then the rest (the gap and the mark, or the
/// detail and the blank after it). The two together are `inner` columns
/// wide whenever `inner` holds the padding and the mark.
pub(super) fn fit_row(
    row: &MenuRow,
    inner: usize,
    spacing: Spacing,
    mark: &str,
) -> (String, String) {
    let pad = " ".repeat(spacing.pad);
    let room = inner.saturating_sub(2 * spacing.pad);
    if row.opens_submenu {
        let tail = spacing.mark_gap + MARK_WIDTH;
        let label = cut(&row.label, room.saturating_sub(tail));
        let gap = room.saturating_sub(label.width() + MARK_WIDTH);
        return (
            format!("{pad}{label}"),
            format!("{}{mark}{pad}", " ".repeat(gap)),
        );
    }
    let label = cut(&row.label, room);
    let detail = fit_detail(&row.detail, room.saturating_sub(label.width()));
    let blank = room.saturating_sub(label.width() + detail.width());
    (
        format!("{pad}{label}"),
        format!("{detail}{}{pad}", " ".repeat(blank)),
    )
}

/// `text` when it fits in `width` columns, else the most of it that fits
/// with `…` after it, the blank before the cut dropped; nothing in no
/// columns.
fn cut(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut kept = String::new();
    let mut used = 0;
    for c in text.chars() {
        let columns = c.width().unwrap_or(0);
        if used + columns + 1 > width {
            break;
        }
        used += columns;
        kept.push(c);
    }
    if width == 0 {
        return kept;
    }
    format!("{}…", kept.trim_end())
}

/// `detail` cut to `room` columns; nothing when all that would be left is
/// the blank before it and the `…`.
fn fit_detail(detail: &str, room: usize) -> String {
    let cut = cut(detail, room);
    if cut.trim() == "…" {
        String::new()
    } else {
        cut
    }
}
