//! What each box and slot of SWARM's graph says, measured, so the layout
//! sizes the boxes to their words instead of cutting them short. Pure:
//! from the graph and, for the agents' lines, a lookup the renderer
//! answers from the app.
//!
//! A slot reads one fact a line:
//!
//! ```text
//!  ⠋  R1  rust-engineer          its icon, code and agent ([`head`])
//!     working                    its state's word ([`Slot::said`])
//!     ← LE · Footer · build…     what it does ([`slot_detail`]), wrapped
//! ```
//!
//! # Invariants
//!
//! - [`measure`] gives one [`BoxText`] per machine and one [`SlotText`]
//!   per slot, in the graph's order.
//! - [`wrap`] never returns a row wider than its width, nor more rows
//!   than it is allowed; a cut ends in `…`.

use super::model::{Slot, SlotFill, SwarmGraph};
use crate::design::{ICON_COLUMNS, ICON_GAP, ROW_INSET};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Most rows a slot's detail wraps to before it is cut with `…`.
pub const DETAIL_ROWS: usize = 4;

/// Columns from a slot's left edge (inside its box's border) to its
/// words: the row inset, the icon column and the gap after it, as list
/// rows have them (`design::NAME_COLUMN`).
pub const WORDS_AT: u16 = to_u16(ROW_INSET + ICON_COLUMNS + ICON_GAP);

/// Columns from a slot's left edge to its icon.
pub const ICON_AT: u16 = to_u16(ROW_INSET);

/// Columns between a slot's code and its agent.
pub const CODE_GAP: &str = "  ";

/// Columns a slot indents each level under an agent on the same box.
pub const INDENT: u16 = 2;

/// A slot's words, measured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotText {
    /// Columns it is indented under the agent that started it
    pub indent: u16,
    /// Columns of its first row's words: its code and agent
    pub head: u16,
    /// Columns of its state's word; 0 for none, and no row for it
    pub status: u16,
    /// What it does, whole: the layout wraps it to the box
    pub detail: String,
}

/// A box's words, measured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoxText {
    /// Columns of its title: its icon column, its name and its state
    pub title: u16,
    pub slots: Vec<SlotText>,
}

/// Every box's and slot's words in `graph`; `node_line` says what the
/// tree's node at an index does, as its list row does.
#[must_use]
pub fn measure(graph: &SwarmGraph, node_line: &dyn Fn(usize) -> Option<String>) -> Vec<BoxText> {
    (graph.machines.iter())
        .map(|machine| {
            let mark = if machine.kind == super::model::MachineKind::Leaf {
                0
            } else {
                ICON_COLUMNS + ICON_GAP
            };
            let status = title_status(machine.status.as_deref());
            let title = mark + machine.name.width() + status.width();
            BoxText {
                title: to_u16(title),
                slots: (machine.slots.iter())
                    .map(|slot| slot_text(slot, node_line))
                    .collect(),
            }
        })
        .collect()
}

fn slot_text(slot: &Slot, node_line: &dyn Fn(usize) -> Option<String>) -> SlotText {
    let (code, who) = head(slot);
    let gap = if code.is_empty() || who.is_empty() {
        0
    } else {
        CODE_GAP.len()
    };
    SlotText {
        indent: indent_of(slot),
        head: to_u16(code.width() + gap + who.width()),
        status: to_u16(slot.said().width()),
        detail: slot_detail(slot, node_line),
    }
}

/// ` · ready` after a box's name, for its state; nothing for none.
#[must_use]
pub fn title_status(status: Option<&str>) -> String {
    status
        .filter(|status| !status.is_empty())
        .map(|status| format!(" · {status}"))
        .unwrap_or_default()
}

/// Columns `slot` is indented under agents on the same box.
#[must_use]
pub fn indent_of(slot: &Slot) -> u16 {
    to_u16(slot.depth).saturating_mul(INDENT)
}

/// A slot's first row: its code, and its agent (`no agents` for an
/// empty one).
#[must_use]
pub fn head(slot: &Slot) -> (&str, &str) {
    let who = if slot.fill == SlotFill::Empty {
        "no agents"
    } else {
        slot.who.as_str()
    };
    (slot.code.as_str(), who)
}

/// What a slot does, under its state: an agent's line, `← CODE` first
/// when another machine runs it; the runner's merge; an entry's progress
/// and place; why the target is broken or held. Nothing when it would
/// only say its state again (`Idle` under `idle`).
#[must_use]
pub fn slot_detail(slot: &Slot, node_line: &dyn Fn(usize) -> Option<String>) -> String {
    let line = match &slot.fill {
        SlotFill::Node(node) => node_line(*node).unwrap_or_default(),
        SlotFill::Target { line }
        | SlotFill::Runner { line }
        | SlotFill::Entry { line, .. }
        | SlotFill::Note { line } => line.clone(),
        SlotFill::Empty => String::new(),
    };
    let line = line.trim().trim_end_matches(" · ").to_owned();
    let line = if repeats(&line, slot.said()) {
        String::new()
    } else {
        line
    };
    match (&slot.parent_code, line.is_empty()) {
        (Some(parent), true) => format!("← {parent}"),
        (Some(parent), false) => format!("← {parent} · {line}"),
        (None, _) => line,
    }
}

/// Whether `line` only says `word` again, give or take case and a
/// trailing `…`.
fn repeats(line: &str, word: &str) -> bool {
    let word = word.trim();
    !word.is_empty() && line.trim_end_matches('…').eq_ignore_ascii_case(word)
}

/// `text` in rows at most `width` columns wide, broken at spaces, a word
/// longer than a row broken where the row ends. Past `most_rows` rows the
/// last row ends in `…`.
#[must_use]
pub fn wrap(text: &str, width: u16, most_rows: usize) -> Vec<String> {
    let width = usize::from(width);
    if width == 0 || most_rows == 0 {
        return Vec::new();
    }
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        let taken = row.width();
        if taken > 0 && taken + 1 + word.width() <= width {
            row.push(' ');
            row.push_str(word);
            continue;
        }
        if taken > 0 {
            rows.push(std::mem::take(&mut row));
        }
        for c in word.chars() {
            let wide = c.width().unwrap_or(0);
            if row.width() + wide > width && !row.is_empty() {
                rows.push(std::mem::take(&mut row));
            }
            row.push(c);
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if rows.len() > most_rows {
        rows.truncate(most_rows);
        if let Some(last) = rows.last_mut() {
            *last = ended(last, width);
        }
    }
    rows
}

/// `row` with `…` at its end, within `width` columns.
fn ended(row: &str, width: usize) -> String {
    let mut out = String::new();
    for c in row.chars() {
        if out.width() + c.width().unwrap_or(0) + 1 > width {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

#[allow(clippy::cast_possible_truncation)] // checked against u16's most
const fn to_u16(value: usize) -> u16 {
    if value > 0xFFFF {
        u16::MAX
    } else {
        value as u16
    }
}
