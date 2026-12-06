//! Budget tracking — exploration, token, and credit budget management.
//!
//! # What "budget" means here
//!
//! The iteration budget is [`crate::AgentLoopConfig::max_iterations`]: a
//! cap on the *model calls* of one turn, by default
//! [`aura_core_types::MAX_TURNS`] (300). It has nothing to do with the
//! context window, which the loop compacts on its own before each model
//! call once it passes `compaction_trigger` (`compact_if_needed` in
//! `agent_loop/context.rs`, tiers and summaries in
//! `aura-context-compaction`), and nothing to do with money: the only
//! spend limits are [`crate::AgentLoopConfig::credit_budget`] (tokens)
//! and the terminal's `AURA_TUI_MAX_TURN_COST_USD`, whose stops name
//! themselves.
//!
//! A channel member once reported "my budget is almost gone, so I'm
//! stopping here" halfway through a multi-batch task. It ran on a cloud
//! machine, whose node kept the 300-call default while the hub's own
//! members run uncapped, and at 60% of it this module told the model to
//! "wrap up immediately ... and stop". Two fixes followed: the hub now
//! asks a cloud member's node for no step limit (as the terminal does),
//! so the warnings never fire for members, and no warning tells an agent
//! to stop. Agents that keep a cap, such as `task` subagents with a
//! `SubagentBudget`, are told it is a cap on model calls, not context,
//! and to finish the change in hand. The hard stop at the cap stays.

/// Budget tracking state.
#[derive(Debug, Default)]
pub struct BudgetState {
    /// Whether the 30% warning has been sent.
    pub warned_30: bool,
    /// Whether the 40% no-write warning has been sent.
    pub warned_40_no_write: bool,
    /// Whether the 60% warning has been sent.
    pub warned_60: bool,
}

/// Exploration tracking state.
///
/// The "approaching budget" warning fields were removed by the
/// cook-loop-fix strip (2026-05) along with the
/// `EXPLORATION_WARNING_*_OFFSET` constants. The remaining `count`
/// field tracks total exploration tool calls for telemetry only —
/// the hard exploration block and its allowance threading were
/// stripped along with `compute_exploration_allowance`.
#[derive(Debug, Default)]
pub struct ExplorationState {
    /// Total exploration tool calls.
    pub count: usize,
}

/// Check if a budget warning should be injected, returning the message if so.
///
/// Each warning names the limit as the turn's cap on model calls and
/// says context is not the issue: an agent told its "budget" is low
/// otherwise reads it as context or money and hands its work back. None
/// tells the agent to stop; the loop stops on its own at the cap.
pub fn check_budget_warning(
    budget: &mut BudgetState,
    utilization: f64,
    had_any_write: bool,
) -> Option<String> {
    let thresholds = aura_config::agent().thinking;
    if utilization >= thresholds.budget_warning_60 && !budget.warned_60 {
        budget.warned_60 = true;
        return Some(format!(
            "NOTE: You have used over 60% of this turn's iteration limit (a cap on model \
             calls; {CONTEXT_NOT_THE_LIMIT}). Finish the change you are making before you \
             start anything new."
        ));
    }

    if utilization >= thresholds.budget_warning_40_no_write
        && !had_any_write
        && !budget.warned_40_no_write
    {
        budget.warned_40_no_write = true;
        return Some(format!(
            "WARNING: You have used 40% of this turn's iteration limit (a cap on model \
             calls; {CONTEXT_NOT_THE_LIMIT}) without making ANY writes. Move from \
             exploring to implementing with what you know."
        ));
    }

    if utilization >= thresholds.budget_warning_30 && !budget.warned_30 {
        budget.warned_30 = true;
        return Some(format!(
            "NOTE: You have used 30% of this turn's iteration limit (a cap on model calls; \
             {CONTEXT_NOT_THE_LIMIT}). Prioritize implementing your solution over further \
             exploration."
        ));
    }

    None
}

/// What every iteration-limit warning says about context.
const CONTEXT_NOT_THE_LIMIT: &str =
    "context is not the limit, it is compacted automatically as it fills";

/// Check if the budget has been exceeded and the loop should stop.
///
/// `max_iterations == usize::MAX` is treated as "unlimited" — the
/// iteration check short-circuits and termination is driven solely by
/// the credit budget (when set). Callers using a wire-protocol u32
/// (e.g. `aura_node::session::state::Session::max_turns`) should
/// map `u32::MAX` → `usize::MAX` before reaching this function.
pub const fn should_stop_for_budget(
    iteration: usize,
    max_iterations: usize,
    avg_tokens_per_iteration: u64,
    total_tokens: u64,
    credit_budget: Option<u64>,
) -> bool {
    if let Some(budget) = credit_budget {
        if total_tokens + avg_tokens_per_iteration > budget {
            return true;
        }
    }

    if max_iterations == usize::MAX {
        return false;
    }

    iteration >= max_iterations.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_budget_warning_30pct() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.31, true);
        assert!(msg.is_some());
        assert!(msg.unwrap().contains("30%"));
        assert!(budget.warned_30);
    }

    #[test]
    fn test_budget_warning_60pct() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.61, true);
        assert!(msg.is_some());
        assert!(msg.unwrap().contains("60%"));
    }

    #[test]
    fn test_no_write_warning_at_40pct() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.41, false);
        assert!(msg.is_some());
        assert!(msg.unwrap().contains("40%"));
    }

    #[test]
    fn test_no_write_warning_skipped_after_write() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.41, true);
        assert!(msg.is_some());
        assert!(msg.unwrap().contains("30%"));
        assert!(!budget.warned_40_no_write);
    }

    #[test]
    fn test_should_stop_for_budget() {
        assert!(should_stop_for_budget(24, 25, 1000, 0, None));
        assert!(!should_stop_for_budget(10, 25, 1000, 0, None));
        assert!(should_stop_for_budget(5, 25, 1000, 9500, Some(10000)));
    }

    #[test]
    fn test_should_stop_at_exact_max_iterations() {
        assert!(should_stop_for_budget(24, 25, 0, 0, None));
        assert!(!should_stop_for_budget(23, 25, 0, 0, None));
    }

    #[test]
    fn test_should_stop_credit_budget_exact_boundary() {
        assert!(should_stop_for_budget(1, 25, 500, 9600, Some(10000)));
        assert!(!should_stop_for_budget(1, 25, 500, 9400, Some(10000)));
    }

    #[test]
    fn test_should_stop_no_budget_only_iterations() {
        assert!(!should_stop_for_budget(0, 25, 0, 0, None));
        assert!(should_stop_for_budget(24, 25, 0, 999_999, None));
    }

    #[test]
    fn test_unlimited_max_iterations_never_stops_for_iterations() {
        // `usize::MAX` is the sentinel for "unlimited iterations" set
        // by `aura_config::MAX_ITERATIONS` (default) and by
        // `aura_node` when the wire-protocol `max_turns == u32::MAX`.
        // The function must never report a stop based on the iteration
        // counter alone — even at very high iteration values.
        assert!(!should_stop_for_budget(0, usize::MAX, 0, 0, None));
        assert!(!should_stop_for_budget(1_000, usize::MAX, 0, 0, None));
        assert!(!should_stop_for_budget(
            usize::MAX - 2,
            usize::MAX,
            0,
            0,
            None
        ));
        // The credit budget still terminates the loop in unlimited mode.
        assert!(should_stop_for_budget(
            42,
            usize::MAX,
            500,
            9_600,
            Some(10_000)
        ));
        assert!(!should_stop_for_budget(
            42,
            usize::MAX,
            500,
            9_400,
            Some(10_000)
        ));
    }

    #[test]
    fn test_budget_warnings_idempotent() {
        let mut budget = BudgetState::default();
        let msg1 = check_budget_warning(&mut budget, 0.31, true);
        assert!(msg1.is_some());
        let msg2 = check_budget_warning(&mut budget, 0.35, true);
        assert!(msg2.is_none(), "Should not repeat 30% warning");
    }

    #[test]
    fn test_budget_warning_60_overrides_30() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.65, true);
        assert!(msg.is_some());
        assert!(msg.unwrap().contains("60%"));
    }

    #[test]
    fn no_warning_tells_the_agent_to_stop_and_each_names_the_iteration_limit() {
        // (utilization, had_any_write, which warning)
        let cases = [
            (0.31, true, "30%"),
            (0.41, false, "40%"),
            (0.61, true, "60%"),
        ];
        for (utilization, had_any_write, expected) in cases {
            let mut budget = BudgetState {
                warned_30: expected != "30%",
                ..BudgetState::default()
            };
            let msg = check_budget_warning(&mut budget, utilization, had_any_write)
                .unwrap_or_else(|| panic!("no warning at {utilization}"));
            assert!(msg.contains(expected), "{msg}");
            assert!(msg.contains("iteration limit"), "{msg}");
            assert!(msg.contains("context is not the limit"), "{msg}");
            let lower = msg.to_lowercase();
            for word in ["stop", "wrap up", "hand back", "budget"] {
                assert!(
                    !lower.contains(word),
                    "{expected} warning says `{word}`: {msg}"
                );
            }
        }
    }

    #[test]
    fn test_budget_no_warning_below_30() {
        let mut budget = BudgetState::default();
        let msg = check_budget_warning(&mut budget, 0.25, true);
        assert!(msg.is_none());
    }

    #[test]
    fn test_exploration_state_defaults() {
        let state = ExplorationState::default();
        assert_eq!(state.count, 0);
    }
}
