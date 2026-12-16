//! What one turn of an agent did, read from its conversation: the plan it
//! wrote and the pushes it made, by the tools that ran.

use super::observe::is_push_tool;
use aura_exec_merge_queue::QueuedPush;
use aura_exec_tools::plan_tools::{
    plan_path_from_output, PlanFile, PlanMeta, PlanTodo, CREATE_PLAN_TOOL_NAME,
};
use aura_exec_tools::todo::{apply_todo_write, TodoItem, TODO_WRITE_TOOL_NAME};
use aura_model::{ContentBlock, Message, Role, ToolResultContent};
use serde::Deserialize;
use std::collections::HashMap;

/// The text blocks of `message`.
fn texts(message: &Message) -> impl Iterator<Item = &str> {
    message.content.iter().filter_map(|block| match block {
        ContentBlock::Text { text } => Some(text.as_str()),
        _ => None,
    })
}

/// Characters of a turn's prompt its message is found by.
const PROMPT_KEY_CHARS: usize = 200;

/// Where the last turn in `messages` starts: the user message holding
/// `prompt`, the text the turn was started with, when it is given and
/// found. Otherwise the last user message with text and no tool results.
/// Messages steered into a running turn are user text too, but they fold
/// into a tool results message or come after the prompt, so the turn's
/// calls before them still count.
fn turn_start(messages: &[Message], prompt: Option<&str>) -> usize {
    let key: Option<String> = prompt
        .map(str::trim)
        .filter(|prompt| !prompt.is_empty())
        .map(|prompt| prompt.chars().take(PROMPT_KEY_CHARS).collect());
    let by_prompt = key.and_then(|key| {
        messages.iter().rposition(|message| {
            message.role == Role::User && texts(message).any(|text| text.contains(&key))
        })
    });
    by_prompt
        .or_else(|| {
            messages.iter().rposition(|message| {
                message.role == Role::User
                    && texts(message).next().is_some()
                    && !message
                        .content
                        .iter()
                        .any(|block| matches!(block, ContentBlock::ToolResult { .. }))
            })
        })
        .unwrap_or(0)
}

/// Each successful tool call of the last turn in `messages`, which was
/// started with `prompt` when known ([`turn_start`]): its tool's name and
/// its result.
pub(crate) fn turn_calls(messages: &[Message], prompt: Option<&str>) -> Vec<(String, String)> {
    calls_from(messages, turn_start(messages, prompt))
}

/// Each successful tool call in `messages` from `start` on: its tool's
/// name and its result.
fn calls_from(messages: &[Message], start: usize) -> Vec<(String, String)> {
    tool_calls_from(messages, start)
        .into_iter()
        .map(|call| (call.name.to_string(), call.result))
        .collect()
}

/// One successful tool call: its tool, what it was called with, and its
/// result.
struct Call<'a> {
    name: &'a str,
    input: &'a serde_json::Value,
    result: String,
}

/// Each successful tool call in `messages` from `start` on.
fn tool_calls_from(messages: &[Message], start: usize) -> Vec<Call<'_>> {
    let blocks = messages
        .get(start..)
        .unwrap_or_default()
        .iter()
        .flat_map(|message| message.content.iter());
    let mut uses: HashMap<&str, (&str, &serde_json::Value)> = HashMap::new();
    let mut calls = Vec::new();
    for block in blocks {
        match block {
            ContentBlock::ToolUse { id, name, input } => {
                uses.insert(id, (name, input));
            }
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error: false,
            } => {
                let Some((name, input)) = uses.get(tool_use_id.as_str()) else {
                    continue;
                };
                let result = match content {
                    ToolResultContent::Text(text) => text.clone(),
                    ToolResultContent::Json(value) => value.to_string(),
                };
                calls.push(Call {
                    name,
                    input,
                    result,
                });
            }
            _ => {}
        }
    }
    calls
}

/// What `create_plan` is called with that the plan row needs.
#[derive(Deserialize)]
struct PlanArgs {
    name: String,
    #[serde(default)]
    overview: String,
    /// The plan's Markdown
    #[serde(default)]
    plan: String,
    #[serde(default)]
    todos: Vec<PlanTodo>,
}

/// The plan the last turn in `messages`, started with `prompt`, wrote
/// last with `create_plan`: its path, and its name, overview, todos and
/// body as the call gave them. `None` when it wrote none, or its call can't be
/// read.
pub(crate) fn written_plan(
    messages: &[Message],
    prompt: Option<&str>,
) -> Option<(String, PlanFile)> {
    let start = turn_start(messages, prompt);
    let call = tool_calls_from(messages, start)
        .into_iter()
        .filter(|call| call.name == CREATE_PLAN_TOOL_NAME)
        .rfind(|call| plan_path_from_output(&call.result).is_some())?;
    let path = plan_path_from_output(&call.result)?.to_string();
    Some((path, plan_of_call(call.input)?))
}

/// The plan a `create_plan` call with `input` writes: its name, overview,
/// todos and body as the call gives them. `None` when `input` can't be
/// read as its arguments.
pub(crate) fn plan_of_call(input: &serde_json::Value) -> Option<PlanFile> {
    let args = PlanArgs::deserialize(input).ok()?;
    Some(PlanFile {
        meta: PlanMeta {
            name: args.name.trim().to_string(),
            overview: args.overview.trim().to_string(),
            todos: args.todos,
            ..PlanMeta::default()
        },
        body: args.plan.trim().to_string(),
    })
}

/// The todo list the last turn in `messages`, started with `prompt`, left
/// with its `todo_write` calls, replayed from an empty list; `None` when
/// it made none. A `merge` call on a list the turn did not start shows
/// the items it names.
pub(crate) fn todo_list(messages: &[Message], prompt: Option<&str>) -> Option<Vec<TodoItem>> {
    let start = turn_start(messages, prompt);
    let mut list: Option<Vec<TodoItem>> = None;
    for call in tool_calls_from(messages, start) {
        if call.name != TODO_WRITE_TOOL_NAME {
            continue;
        }
        let current = list.as_deref().unwrap_or_default();
        if let Ok(next) = apply_todo_write(current, call.input) {
            list = Some(next);
        }
    }
    list
}

/// The plan the last turn in `messages`, started with `prompt`, wrote
/// with `create_plan`, if any.
pub(crate) fn wrote_plan(messages: &[Message], prompt: Option<&str>) -> Option<String> {
    turn_calls(messages, prompt)
        .into_iter()
        .filter(|(name, _)| name == CREATE_PLAN_TOOL_NAME)
        .find_map(|(_, text)| plan_path_from_output(&text).map(str::to_string))
}

/// Whether the last turn in `messages`, started with `prompt`, ended
/// asking something: its last reply's text ends in a question. A planning
/// turn that asks waits for the answer; one that just ends is done.
pub(crate) fn asked(messages: &[Message], prompt: Option<&str>) -> bool {
    let start = turn_start(messages, prompt);
    messages
        .get(start..)
        .unwrap_or_default()
        .iter()
        .rev()
        .find(|message| message.role == Role::Assistant && texts(message).next().is_some())
        .is_some_and(|reply| {
            let text: String = texts(reply).collect::<Vec<_>>().join("\n");
            let last = text.trim_end().trim_end_matches(['*', '_', '`', ')']);
            last.ends_with('?')
        })
}

/// A clean no-op finishes the flow, but has no push to report to the queue.
#[derive(Default)]
pub(crate) struct Shipping {
    pub pushes: Vec<QueuedPush>,
    clean_noop: bool,
}

impl Shipping {
    pub(crate) fn finished(&self) -> bool {
        self.clean_noop || !self.pushes.is_empty()
    }
}

/// The shipping results of this turn's successful calls only.
pub(crate) fn shipping(messages: &[Message], prompt: Option<&str>) -> Shipping {
    shipping_from(messages, turn_start(messages, prompt))
}

/// The pushes made with the push tools in `messages` from `start` on.
pub(crate) fn pushes_from(messages: &[Message], start: usize) -> Vec<QueuedPush> {
    shipping_from(messages, start).pushes
}

fn shipping_from(messages: &[Message], start: usize) -> Shipping {
    let mut shipping = Shipping::default();
    for (name, text) in calls_from(messages, start) {
        if !is_push_tool(&name) {
            continue;
        }
        if let Some(push) = super::observe::push_of(&text) {
            shipping.pushes.push(push);
        } else if name == "git_ship" {
            shipping.clean_noop |= serde_json::from_str::<serde_json::Value>(&text)
                .is_ok_and(|v| v["outcome"] == "clean_noop" && v["pushed"] == false);
        }
    }
    shipping.pushes = super::observe::distinct(shipping.pushes);
    shipping
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How `create_plan` reports the plan it saved.
    const SAVED_PREFIX: &str = "Plan saved: ";

    const PUSHED: &str = r#"{"merge_queue":{"branch":"aura/a","head":"abc"}}"#;

    fn text(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
        }
    }

    fn call(id: &str, name: &str, result: &str, is_error: bool) -> [Message; 2] {
        [
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::ToolUse {
                    id: id.to_string(),
                    name: name.to_string(),
                    input: serde_json::json!({}),
                }],
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: id.to_string(),
                    content: ToolResultContent::Text(result.to_string()),
                    is_error,
                }],
            },
        ]
    }

    #[test]
    fn only_the_last_turns_good_calls_count() {
        let mut messages = vec![text(Role::User, "first task")];
        messages.extend(call("1", "git_push", PUSHED, false));
        messages.push(text(Role::User, "second task"));
        messages.extend(call("2", "read_file", "x", false));
        messages.extend(call("3", "git_ship", "broken", true));
        let calls = turn_calls(&messages, None);
        assert_eq!(calls, [("read_file".to_string(), "x".to_string())]);
        assert!(shipping(&messages, None).pushes.is_empty());
    }

    #[test]
    fn a_push_from_a_node_before_the_queue_is_queued_without_a_marker() {
        let old = r#"{"pushed":true,"remote":"origin","branch":"aura/re-re36","commits":[{"sha":"bbb222","message":"m"}]}"#;
        let mut messages = vec![text(Role::User, "task")];
        messages.extend(call("1", "git_commit_push", old, false));
        let found = shipping(&messages, None).pushes;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].branch, "aura/re-re36");
        assert_eq!(found[0].head, "bbb222");
        assert_eq!(found[0].remote.as_deref(), Some("origin"));
        // The same text from another tool is not a push.
        let mut forged = vec![text(Role::User, "task")];
        forged.extend(call("2", "run_command", old, false));
        assert!(shipping(&forged, None).pushes.is_empty());
    }

    #[test]
    fn replay_does_not_recover_a_review_only_push() {
        let output =
            r#"{"pushed":true,"queued":false,"branch":"review","commits":[{"sha":"abc"}]}"#;
        let messages = call("1", "git_push", output, false);
        assert!(shipping(&messages, None).pushes.is_empty());
        assert!(pushes_from(&messages, 0).is_empty());
    }

    const CLEAN_NOOP: &str = r#"{"outcome":"clean_noop","pushed":false}"#;

    #[test]
    fn clean_ship_finishes_handed_out_work_without_a_queue_entry() {
        use super::super::flow::{Flows, Next, TurnEnd};
        use aura_core_types::AgentId;

        let result = shipping(&call("1", "git_ship", CLEAN_NOOP, false), None);
        assert!(result.pushes.is_empty());
        for already_asked in [false, true] {
            let flows = Flows::default();
            let agent = AgentId::generate();
            flows.hand_out(agent);
            assert!(flows.build_unplanned(agent));
            let mut end = TurnEnd {
                ok: true,
                wrote_plan: None,
                shipped: false,
                asked: false,
            };
            if already_asked {
                assert_eq!(flows.turn_ended(agent, end), Next::AskToShip);
            }
            end.shipped = result.finished();
            assert_eq!(flows.turn_ended(agent, end), Next::Normal);
            assert!(flows.take_finished(agent));
        }
    }

    #[test]
    fn only_an_explicit_successful_clean_ship_in_this_turn_counts() {
        let mut messages = call("1", "git_ship", CLEAN_NOOP, false).to_vec();
        messages.push(text(Role::User, "new task"));
        messages.extend(call("2", "git_ship", CLEAN_NOOP, true));
        messages.extend(call("3", "git_push", CLEAN_NOOP, false));
        messages.extend(call("4", "git_ship", r#"{"pushed":false}"#, false));
        assert!(!shipping(&messages, None).finished());
    }

    #[test]
    fn pushes_count_only_from_push_tools() {
        let mut messages = vec![text(Role::User, "task")];
        messages.extend(call("1", "run_command", PUSHED, false));
        assert!(shipping(&messages, None).pushes.is_empty());
        messages.extend(call("2", "git_ship", PUSHED, false));
        messages.extend(call("3", "git_push", PUSHED, false));
        assert_eq!(
            shipping(&messages, None).pushes.len(),
            1,
            "the repeat is dropped"
        );
    }

    /// A message steered into a running turn, as the agent loop adds it:
    /// folded into the last tool results message.
    fn steer_into(messages: &mut [Message], text: &str) {
        if let Some(last) = messages.last_mut() {
            last.content.push(ContentBlock::Text {
                text: text.to_string(),
            });
        }
    }

    #[test]
    fn a_message_steered_in_after_create_plan_keeps_the_plan_this_turns() {
        let wrote = &format!("{SAVED_PREFIX}.aura/plans/a.plan.md");
        let mut messages = vec![text(Role::User, "older task")];
        messages.push(text(Role::User, "Plan the footer fix."));
        messages.extend(call("1", CREATE_PLAN_TOOL_NAME, wrote, false));
        steer_into(&mut messages, "also check the header");
        messages.extend(call("2", "read_file", "x", false));
        // A steered message after an assistant reply is a user text
        // message of its own.
        messages.push(text(Role::User, "and the links"));
        let found = wrote_plan(&messages, Some("Plan the footer fix."));
        assert_eq!(found.as_deref(), Some(".aura/plans/a.plan.md"));
        // Without the prompt, the folded steering still doesn't start a turn.
        messages.pop();
        assert_eq!(
            wrote_plan(&messages, None).as_deref(),
            Some(".aura/plans/a.plan.md")
        );
    }

    #[test]
    fn a_plan_counts_only_when_create_plan_wrote_it_this_turn() {
        let wrote = &format!("{SAVED_PREFIX}.aura/plans/a.plan.md");
        let mut messages = vec![text(Role::User, "task")];
        messages.extend(call("1", "read_file", wrote, false));
        assert_eq!(wrote_plan(&messages, None), None);
        messages.extend(call("2", CREATE_PLAN_TOOL_NAME, wrote, false));
        assert_eq!(
            wrote_plan(&messages, None).as_deref(),
            Some(".aura/plans/a.plan.md")
        );
    }

    fn call_with(id: &str, name: &str, input: serde_json::Value, result: &str) -> [Message; 2] {
        let [mut used, done] = call(id, name, result, false);
        if let Some(ContentBlock::ToolUse { input: at, .. }) = used.content.first_mut() {
            *at = input;
        }
        [used, done]
    }

    #[test]
    fn the_plan_written_this_turn_comes_with_its_todos() {
        let saved =
            format!("{SAVED_PREFIX}.aura/plans/a.plan.md\nCreated plan 'Fix' with 2 todos:");
        let input = serde_json::json!({
            "name": " Fix the footer ",
            "plan": "body",
            "todos": [{"id": "read", "content": "Read it"}, {"id": "fix", "content": "Fix it"}]
        });
        let mut messages = vec![text(Role::User, "task")];
        messages.extend(call_with("1", CREATE_PLAN_TOOL_NAME, input, &saved));
        let (path, plan) = written_plan(&messages, None).expect("the plan");
        assert_eq!(path, ".aura/plans/a.plan.md");
        assert_eq!(plan.meta.name, "Fix the footer");
        let ids: Vec<&str> = plan.meta.todos.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["read", "fix"]);
        assert_eq!(plan.progress(), (0, 2));
        messages.push(text(Role::User, "next task"));
        assert!(written_plan(&messages, None).is_none(), "not this turn's");
    }

    #[test]
    fn the_turns_todo_list_replays_its_todo_writes() {
        let mut messages = vec![text(Role::User, "build")];
        assert_eq!(todo_list(&messages, None), None, "no todo_write");
        let full = serde_json::json!({"todos": [
            {"id": "read", "content": "Read it", "status": "completed"},
            {"id": "fix", "content": "Fix it", "status": "in_progress"}
        ]});
        messages.extend(call_with("1", TODO_WRITE_TOOL_NAME, full, "ok"));
        let merge =
            serde_json::json!({"merge": true, "todos": [{"id": "fix", "status": "completed"}]});
        messages.extend(call_with("2", TODO_WRITE_TOOL_NAME, merge, "ok"));
        let list = todo_list(&messages, None).expect("a list");
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|item| item.status.is_closed()), "{list:?}");
    }
}
