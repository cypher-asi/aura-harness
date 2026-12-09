//! What a sidekick chat's turn gets from Notes: its note tools, the
//! limit of tool rounds, and a line naming its note at the top of the
//! prompt. A chat about no note gets none of them, and no other agent
//! gets the note tools.

use super::NotesHandle;
use aura_agent::AgentLoop;
use aura_core_notes::limits::MAX_TOOL_ROUNDS;
use aura_core_types::AgentId;
use aura_exec_tools::notes::{is_note_tool, note_tool_definitions};
use aura_model::ToolDefinition;

/// `tools` and `agent_loop` fitted to `agent`'s chat: the note tools for
/// a sidekick chat (`edit_note` only while its note may be edited) and at
/// most [`MAX_TOOL_ROUNDS`] tool rounds before its reply; no note tools
/// for any other agent.
#[must_use]
pub(crate) fn fit_turn(
    notes: Option<&NotesHandle>,
    agent: AgentId,
    mut agent_loop: AgentLoop,
    mut tools: Vec<ToolDefinition>,
) -> (AgentLoop, Vec<ToolDefinition>) {
    tools.retain(|tool| !is_note_tool(&tool.name));
    let Some(ties) = notes.map(NotesHandle::ties) else {
        return (agent_loop, tools);
    };
    if ties.note_of(agent).is_none() {
        return (agent_loop, tools);
    }
    tools.extend(note_tool_definitions(ties.may_edit(agent)));
    let rounds = usize::try_from(MAX_TOOL_ROUNDS).unwrap_or(usize::MAX);
    let config = agent_loop.config_mut();
    // One call per tool round, and one more for the reply after them.
    config.max_iterations = config.max_iterations.min(rounds + 1);
    (agent_loop, tools)
}

/// `preamble` with a line naming the note `agent`'s chat is about, and
/// whether it may edit it, when it is a sidekick chat.
#[must_use]
pub(crate) fn with_chat_note(
    notes: Option<&NotesHandle>,
    agent: AgentId,
    preamble: Option<String>,
) -> Option<String> {
    let Some(ties) = notes.map(NotesHandle::ties) else {
        return preamble;
    };
    let Some(note) = ties.note_of(agent) else {
        return preamble;
    };
    let editing = if ties.may_edit(agent) {
        "You may edit it with edit_note."
    } else {
        "You may not edit it."
    };
    let line = format!(
        "This chat is about the note {note} ({}). {editing}",
        note.path.stem()
    );
    Some(match preamble {
        Some(rest) => format!("{line}\n{rest}"),
        None => line,
    })
}
