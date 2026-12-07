//! Bound repeated argument refusals across tools and failed assignments.
//! Rewording a call or reading status does not resolve its validation error.

use super::{LoopState, ToolCallInfo, ToolCallResult};
use aura_core_types::trace::{DecisionSource, HarnessAction, HarnessDecision};
use aura_core_types::ToolResultKind;
use serde_json::json;

const WARN_AFTER: u32 = 3;
const STOP_AFTER: u32 = 4;

pub(super) fn guard(
    calls: &[ToolCallInfo],
    results: &[ToolCallResult],
    state: &mut LoopState,
    warnings: &mut Vec<String>,
) -> Option<String> {
    for result in results {
        let Some(call) = calls.iter().find(|call| call.id == result.tool_use_id) else {
            continue;
        };
        let scope = scope(call);
        if !result.is_error {
            state
                .failed_tool_attempts
                .retain(|(who, _), _| who != &scope);
            continue;
        }
        let error = result.content.trim();
        if result.kind == ToolResultKind::CompactionStructural
            || !(call.name == "assign" || error.starts_with("invalid arguments:"))
        {
            continue;
        }
        let count = state
            .failed_tool_attempts
            .entry((scope, error.to_string()))
            .or_default();
        *count = count.saturating_add(1);
        let count = *count;
        if call.name == "assign" && count == 1 {
            warnings.push(
                "The assignment failed. For an existing member, set `to` to its code and omit \
                 `agent` and `placement` (or use null). For a new member, set `agent` and omit \
                 `to`. Check the specific error before retrying; if it cannot be corrected, \
                 report the blocker."
                    .into(),
            );
        }
        if count == WARN_AFTER {
            warnings.push(format!(
                "{} has failed {count} times with the same refusal. Correct the arguments or \
                 underlying blocker before retrying. Rewording the request does not fix it. \
                 If blocked, report the tool error.",
                call.name
            ));
            state.decide(decision(call, count, false));
        }
        if count >= STOP_AFTER {
            state.decide(decision(call, count, true));
            return Some(format!(
                "Aura stopped a repeated tool refusal loop after {count} failures from {}. \
                 Resolve the tool error before retrying: {error}",
                call.name
            ));
        }
    }
    None
}

/// Validation failures count across changed inputs; assignments are scoped
/// to a member (or the permanent agent when starting new work).
fn scope(call: &ToolCallInfo) -> String {
    if call.name == "assign" {
        for field in ["to", "agent"] {
            if let Some(name) = call.input[field]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return format!(
                    "assign:{field}:{}",
                    name.trim_start_matches('@').to_ascii_lowercase()
                );
            }
        }
    }
    call.name.clone()
}

fn decision(call: &ToolCallInfo, count: u32, stop: bool) -> HarnessDecision {
    let action = if stop {
        HarnessAction::Stop {
            reason: "tool_no_progress".into(),
        }
    } else {
        HarnessAction::Warn {
            message: "tool call refused repeatedly".into(),
        }
    };
    HarnessDecision::new(DecisionSource::ToolPipeline, "tool_refusal_guard", action)
        .with_trigger(json!({"tool": call.name, "failures": count,
            "warn_after": WARN_AFTER, "stop_after": STOP_AFTER}))
        .with_alternatives(if stop { &["warn", "allow"] } else { &["allow"] })
        .with_tool_use(call.id.clone())
}

#[cfg(test)]
mod tests;
