//! Bound failed delegation even when the model rewords the same brief.

use super::super::{decisions, LoopState};
use crate::types::{ToolCallInfo, ToolCallResult};
use aura_core_types::ToolResultKind;

pub(crate) const WARN_AFTER: u32 = 3;
pub(crate) const STOP_AFTER: u32 = 4;

/// Count the same error for the same recipient, not the whole brief: changing
/// its wording cannot fix invalid routing arguments. Reads do not reset this;
/// a successful assignment to that recipient does. Other recipients and
/// different errors have independent budgets.
pub(super) fn guard(
    calls: &[ToolCallInfo],
    results: &[ToolCallResult],
    state: &mut LoopState,
    side_messages: &mut Vec<String>,
) -> Option<String> {
    for result in results {
        let Some(call) = calls
            .iter()
            .find(|c| c.id == result.tool_use_id && c.name == "assign")
        else {
            continue;
        };
        let target = target(call);
        if !result.is_error {
            state
                .failed_assignment_attempts
                .retain(|(to, _), _| to != &target);
            continue;
        }
        if result.kind == ToolResultKind::CompactionStructural {
            continue;
        }
        let key = (target.clone(), result.content.clone());
        let count = state.failed_assignment_attempts.entry(key).or_default();
        *count = count.saturating_add(1);
        let count = *count;
        if count == WARN_AFTER {
            side_messages.push(format!(
                "Assigning work to {target} has failed {count} times with the same error. \
                 Do not repeat it or just reword the brief. Correct the arguments using \
                 the error below, or explain the blocker. One more failure with this \
                 error will stop this turn.\n{}",
                result.content
            ));
            state.decide(decisions::failed_assignment_guard(call, count, false));
        }
        if count >= STOP_AFTER {
            state.decide(decisions::failed_assignment_guard(call, count, true));
            return Some(format!(
                "Aura stopped retrying `assign` for {target} after {count} failures with \
                 the same error. These attempts did not assign work. Correct the arguments \
                 before retrying.\n{}",
                result.content
            ));
        }
    }
    None
}

fn target(call: &ToolCallInfo) -> String {
    for field in ["to", "agent"] {
        if let Some(name) = call.input.get(field).and_then(|v| v.as_str()) {
            let name = name.trim();
            if !name.is_empty() {
                return if field == "to" {
                    format!("member {}", name.to_ascii_uppercase())
                } else {
                    format!("agent {}", name.to_ascii_lowercase())
                };
            }
        }
    }
    "an unspecified recipient".to_string()
}

#[cfg(test)]
mod tests;
