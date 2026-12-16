//! The scripted model's replies for the software factory's tests.

use super::*;

/// The software factory's calls: "factory: plan the footer fix" writes a
/// plan with `create_plan`, the ship prompt calls `git_ship`, and "Collapse
/// the members' subagents" and "Design the login flow" are answered with a
/// question.
pub(super) fn factory_call(last: &str) -> Option<MockResponse> {
    // A planning task the model answers with a question, as it does when
    // it needs the user before it can plan: it keeps planning.
    if last.contains("Collapse the members' subagents") || last.contains("Design the login flow") {
        return Some(MockResponse::text(
            "Should the subagents fold under their member, or under the channel?",
        ));
    }
    let call = |name: &str, input: serde_json::Value| {
        Some(MockResponse::tool_use(format!("toolu_{name}"), name, input))
    };
    if last.contains("factory: plan the footer fix") {
        return call(
            "create_plan",
            serde_json::json!({
                "name": "Footer fix",
                "overview": "Make the footer links work.",
                "plan": "## Fix\n\nPoint the footer links at their pages.",
                "todos": [{ "id": "links", "content": "Fix the footer links" }],
            }),
        );
    }
    if last.contains("notes: tidy the list") {
        return call(
            "edit_note",
            serde_json::json!({ "command": "str_replace", "old_str": "- b", "new_str": "- B" }),
        );
    }
    if last.contains("Ship it now: call git_ship") {
        return call(
            "git_ship",
            serde_json::json!({ "message": "Fix the footer links" }),
        );
    }
    None
}
