//! The agent's turn: where it starts in the chat, and the kernel records it
//! wrote.

use super::{App, DetailView, NotificationType};
use crate::components::Message;
use crate::events::{MessageRole, RecordSummary};

/// Records stamped up to this long before a prompt still count as its
/// turn's, as the kernel and the chat read the clock apart.
const RECORD_CLOCK_SLACK_MS: u64 = 1000;

/// The records of `records` the turn whose prompt was sent at
/// `started_ms` wrote, in their order: those stamped from then until the
/// next prompt, at `ended_ms`, or since then when it is the last turn.
/// Both ends allow [`RECORD_CLOCK_SLACK_MS`] for the clocks reading apart.
pub(crate) fn turn_records<'a>(
    records: impl IntoIterator<Item = &'a RecordSummary>,
    started_ms: u64,
    ended_ms: Option<u64>,
) -> impl Iterator<Item = &'a RecordSummary> {
    let since = started_ms.saturating_sub(RECORD_CLOCK_SLACK_MS);
    let until = ended_ms.map(|ended| ended.saturating_sub(RECORD_CLOCK_SLACK_MS));
    records
        .into_iter()
        .filter(move |r| r.ts_ms >= since && until.is_none_or(|until| r.ts_ms < until))
}

impl App {
    /// When the latest prompt was sent, in Unix milliseconds.
    #[must_use]
    pub(crate) fn turn_started_ms(&self) -> Option<u64> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role() == MessageRole::User && m.shell_run().is_none())
            .map(Message::timestamp_ms)
    }

    /// Show the first kernel record of the turn whose prompt was sent at
    /// `started_ms` over the chat, lit on the KERNEL tab above the turn's
    /// other records.
    pub(super) fn show_turn_records(&mut self, started_ms: u64) {
        let since = started_ms.saturating_sub(RECORD_CLOCK_SLACK_MS);
        let Some(index) = self.records.items.iter().position(|r| r.ts_ms >= since) else {
            self.notifications.show(Some((
                "No kernel records for this turn yet".to_string(),
                NotificationType::Warning,
            )));
            return;
        };
        self.show_record_at(index);
    }

    /// Show the kernel record numbered `seq` over the chat, lit on the
    /// KERNEL tab, as a record listed under a thought asks.
    pub(super) fn show_record_seq(&mut self, seq: u64) {
        let Some(index) = self.records.items.iter().position(|r| r.seq == seq) else {
            self.notifications.show(Some((
                format!("Kernel record {seq} is no longer listed"),
                NotificationType::Warning,
            )));
            return;
        };
        self.show_record_at(index);
    }

    fn show_record_at(&mut self, index: usize) {
        if self.show_kernel_record(index) {
            self.open_detail(DetailView::Record);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::turn_records;
    use crate::events::RecordSummary;

    fn record(seq: u64, ts_ms: u64) -> RecordSummary {
        RecordSummary {
            seq,
            timestamp: String::new(),
            full_hash: String::new(),
            hash_suffix: String::new(),
            tx_kind: String::new(),
            sender: String::new(),
            message: String::new(),
            action_count: 0,
            effect_status: String::new(),
            status: crate::events::RecordStatus::Ok,
            info: String::new(),
            what: String::new(),
            group: String::new(),
            detail: String::new(),
            error_details: String::new(),
            tx_id: String::new(),
            agent_id: String::new(),
            ts_ms,
            policy: None,
        }
    }

    fn seqs(records: &[RecordSummary], started: u64, ended: Option<u64>) -> Vec<u64> {
        turn_records(records, started, ended)
            .map(|r| r.seq)
            .collect()
    }

    #[test]
    fn a_turn_takes_records_from_its_prompt_to_the_next_with_slack_at_both_ends() {
        let records = [
            record(1, 8_999),
            record(2, 9_000),
            record(3, 15_000),
            record(4, 18_999),
            record(5, 19_000),
        ];
        assert_eq!(seqs(&records, 10_000, Some(20_000)), [2, 3, 4]);
        assert_eq!(seqs(&records, 20_000, None), [5]);
    }

    #[test]
    fn the_last_turn_runs_on_with_no_end() {
        let records = [record(1, 500), record(2, 50_000), record(3, 900_000)];
        assert_eq!(seqs(&records, 40_000, None), [2, 3]);
        assert_eq!(seqs(&records, 0, None), [1, 2, 3]);
    }
}
