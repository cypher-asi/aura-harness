//! The kernel records a block lists under its thinking steps.
//!
//! Under an open thinking step sits a `records for this turn` row, a fold
//! that starts closed (open under `Ctrl+O`, as every step is) and, open,
//! lists the records the step's turn wrote: those stamped from its
//! prompt until the next ([`turn_records`]). A click on a listed record
//! shows it in the Kernel panel.
//!
//! What a block lists is worked out before it is laid out
//! ([`StepRecords::of`]) and goes into its revision, so a block with a
//! list open is laid out again as records come in, and one without keeps
//! its cached lines.

use super::{GroupState, TurnPlace};
use crate::app::{turn_records, ToggleRow, ToggleTarget};
use crate::components::{Activity, Message};
use crate::events::RecordSummary;
use crate::renderer::activity::{records_link, records_row, Marks, StepNumber};
use crate::Theme;
use ratatui::text::Line;
use std::collections::{HashMap, VecDeque};

/// Most records listed under one thought; a row after them says how many
/// more the Kernel panel holds, and shows them there.
const MOST_LISTED: usize = 20;

/// What the open `records for this turn` rows list, and which are open.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RecordsState<'a> {
    /// Rows the user opened (`true`) or closed, by the thinking step's
    /// message id; the rest follow `Ctrl+O`
    pub open: &'a HashMap<u64, bool>,
    /// The agent's kernel records, oldest first
    pub items: &'a VecDeque<RecordSummary>,
}

/// A record as listed: its seq, which a click shows, and its row's text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Listed {
    seq: u64,
    text: String,
}

/// What a block lists under its thinking steps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(super) struct StepRecords {
    /// Its open thinking steps whose records row is open, by message id
    open: Vec<u64>,
    /// The turn's first records, when any row is open
    listed: Vec<Listed>,
    /// The turn's records past those
    more: usize,
}

impl StepRecords {
    /// What the block of `members`, at `place` in its turn, lists.
    pub(super) fn of(members: &[&Message], place: &TurnPlace<'_>, groups: &GroupState<'_>) -> Self {
        let Some(records) = groups.records else {
            return Self::default();
        };
        let open: Vec<u64> = (members.iter())
            .filter(|m| m.is_expanded() && matches!(m.activity_step(), Some(Activity::Thinking(_))))
            .map(|m| m.version().0)
            .filter(|id| records.open.get(id).copied().unwrap_or(groups.expand_all))
            .collect();
        if open.is_empty() {
            return Self::default();
        }
        let mut turn = turn_records(records.items, place.started_ms, place.ended_ms);
        let listed = turn.by_ref().take(MOST_LISTED).map(listed).collect();
        Self {
            open,
            listed,
            more: turn.count(),
        }
    }

    /// Whether the records row under the step with message `id` is open.
    fn is_open(&self, id: u64) -> bool {
        self.open.contains(&id)
    }
}

/// `record` as a row reads: its time, seq, kind and what it is about.
fn listed(record: &RecordSummary) -> Listed {
    let about = [&record.what, &record.info]
        .into_iter()
        .find(|about| !about.is_empty());
    let mut text = format!("{}  #{}  {}", record.timestamp, record.seq, record.tx_kind);
    if let Some(about) = about {
        text.push_str("  ");
        text.push_str(about);
    }
    Listed {
        seq: record.seq,
        text,
    }
}

/// Where the records rows go and how they are drawn.
pub(super) struct RecordsAt<'a> {
    pub(super) records: &'a StepRecords,
    pub(super) place: &'a TurnPlace<'a>,
    pub(super) number: Option<StepNumber>,
    pub(super) look: (usize, &'a Theme, Marks<'a>),
}

/// After `member`'s open thinking `step`, the `records for this turn`
/// row, and when it is open the records under it, with their rows that
/// toggle.
pub(super) fn push_records_rows(
    (lines, toggles): (&mut Vec<Line<'static>>, &mut Vec<ToggleRow>),
    (member, step): (&Message, &Activity),
    at: &RecordsAt<'_>,
) {
    if !member.is_expanded() || !matches!(step, Activity::Thinking(_)) {
        return;
    }
    let (width, theme, marks) = at.look;
    let id = member.version().0;
    let open = at.records.is_open(id);
    let mut push = |line: Line<'static>, target: Option<ToggleTarget>| {
        if let Some(target) = target {
            toggles.push(ToggleRow {
                line: lines.len(),
                target,
                open: open && target == ToggleTarget::StepRecords(id),
            });
        }
        lines.push(line);
    };
    let link = records_link(open, at.number, marks, width, theme);
    push(link, Some(ToggleTarget::StepRecords(id)));
    if !open {
        return;
    }
    let row = |text: &str| records_row(text, at.number, width, theme);
    let records = at.records;
    if records.listed.is_empty() {
        push(row("no kernel records for this turn yet"), None);
    }
    for record in &records.listed {
        push(row(&record.text), Some(ToggleTarget::Record(record.seq)));
    }
    if records.more > 0 {
        let more = format!("… {} more in KERNEL", records.more);
        let target = ToggleTarget::TurnRecords(at.place.started_ms);
        push(row(&more), Some(target));
    }
}
