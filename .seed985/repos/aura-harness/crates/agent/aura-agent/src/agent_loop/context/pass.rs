//! Whether a compaction pass runs, whether what it did is kept, and the
//! context's size after it.

use aura_context_compaction::{self as compaction, CompactionAction, CompactionReport};
use aura_model::ToolDefinition;

use super::super::state::History;
use super::super::{AgentLoopConfig, LoopState};
use super::CompactionOutcome;

/// Least share, in percent, of the messages' characters a local
/// compaction pass must cut to be kept (see [`super::compact_if_needed`]).
pub(super) const MIN_LOCAL_CUT_PERCENT: usize = 10;

/// The size of the context before a compaction: the token estimate and
/// the characters of its messages.
#[derive(Debug, Clone, Copy)]
pub(super) struct Before {
    pub(super) tokens: u64,
    pub(super) chars: usize,
}

/// Whether a compaction pass runs at `pressure`: at or above the
/// configured trigger, and only when the turn hasn't compacted yet
/// (`compacted`) or the window is nearly full (`summary_at`).
pub(super) fn runs_a_pass(
    config: &AgentLoopConfig,
    summary_at: f64,
    pressure: f64,
    compacted: bool,
) -> bool {
    let triggered = config
        .compaction_trigger
        .is_none_or(|trigger| pressure >= trigger);
    triggered && (!compacted || pressure >= summary_at)
}

/// The outcome of the pass that produced `report`. A pass that cut less
/// than [`MIN_LOCAL_CUT_PERCENT`] is undone, the history put back to
/// `history`: a summary it asked for still runs, and a pass that asked
/// for none asks for one now.
pub(super) fn keep_or_undo(
    state: &mut LoopState,
    history: History,
    report: CompactionReport,
) -> CompactionOutcome {
    let cut = report.before_chars.saturating_sub(report.after_chars);
    let enough =
        cut.saturating_mul(100) >= report.before_chars.saturating_mul(MIN_LOCAL_CUT_PERCENT);
    match report.action {
        CompactionAction::None => CompactionOutcome::None,
        CompactionAction::Applied(tier) if enough => CompactionOutcome::Applied(tier),
        CompactionAction::Applied(_) => {
            state.messages = history;
            compaction::forced_summary_input(&state.messages)
                .map_or(CompactionOutcome::None, CompactionOutcome::NeedsSummary)
        }
        CompactionAction::NeedsSummary(input) => {
            if !enough {
                state.messages = history;
            }
            CompactionOutcome::NeedsSummary(input)
        }
    }
}

/// The provider's token count for the context once a compaction cut its
/// messages from `before.chars` to `after_chars` characters: the count
/// before, cut in the same proportion as the characters of the messages,
/// system prompt and tools together. Never the `chars / 4` heuristic
/// alone, which undercounts code and JSON: the cut would look far larger
/// than it was, and the next call's pressure read low.
pub(super) fn tokens_after(
    config: &AgentLoopConfig,
    tools: &[ToolDefinition],
    before: Before,
    after_chars: usize,
) -> u64 {
    let fixed = config.system_prompt.len() + compaction::tools_chars(tools);
    let total = (fixed + before.chars) as u128;
    if total == 0 {
        return before.tokens;
    }
    let kept = (fixed + after_chars) as u128;
    u64::try_from(u128::from(before.tokens) * kept / total).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
