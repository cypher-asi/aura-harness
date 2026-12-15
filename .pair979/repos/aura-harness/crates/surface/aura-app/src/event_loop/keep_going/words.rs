//! What the keep-going sweep says: the ask a coordinator gets, the line
//! its chat shows, and the post its channel gets when asking didn't help;
//! and the marker that tells when a coordinator's todos changed.

use super::ASKS;
use aura_core_types::AgentId;
use aura_exec_tools::todo::TodoItem;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What `todos` and the reports owed for them (`owed`: todo to member) are
/// now, so a change in either shows: each open todo's id, content, state,
/// `needs_user` and `after`, and which member owes a report for which.
pub(super) fn marker(todos: &[TodoItem], owed: &HashMap<String, AgentId>) -> u64 {
    let mut hasher = DefaultHasher::new();
    for todo in todos.iter().filter(|todo| todo.status.is_open()) {
        (
            &todo.id,
            &todo.content,
            todo.status.checkbox(),
            &todo.needs_user,
            &todo.after,
        )
            .hash(&mut hasher);
    }
    let mut owed: Vec<(&String, String)> = owed
        .iter()
        .map(|(todo, member)| (todo, member.to_hex()))
        .collect();
    owed.sort();
    owed.hash(&mut hasher);
    hasher.finish()
}

/// What a coordinator is told when nobody is on `unstarted`.
pub(super) fn ask(unstarted: &[&TodoItem]) -> String {
    let mut text = String::from("Nobody is on these open todos, so their work has stopped:\n");
    push_list(&mut text, unstarted);
    text.push_str(
        "\nStart each one now, side by side, each with its own member and its `todo_id`, \
         whatever else is running. Where a choice is open, take the option its plan or doc \
         recommends, or the safe, conventional one, and say it in one line. Close what is done. \
         Set `after` on one that can only start once another todo is done, and `needs_user` on \
         one only the user can move.",
    );
    text
}

/// The line a coordinator's chat shows when it is asked about `count`
/// todos.
pub(super) fn shown(count: usize) -> String {
    if count == 1 {
        "An open todo had nobody on it, so the coordinator was asked to start it.".to_string()
    } else {
        format!(
            "{count} open todos had nobody on them, so the coordinator was asked to start them."
        )
    }
}

/// The channel's post when asking its coordinator didn't start
/// `unstarted`.
pub(super) fn post(unstarted: &[&TodoItem]) -> String {
    let mut text = format!(
        "Nobody has started these todos, and asking the coordinator {ASKS} times didn't change \
         that:\n"
    );
    push_list(&mut text, unstarted);
    text.push_str("Say how they should go on, or cancel them.");
    text
}

fn push_list(text: &mut String, todos: &[&TodoItem]) {
    for todo in todos {
        let content = todo
            .content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        text.push_str(&format!(
            "- {} {}: {content}\n",
            todo.status.checkbox(),
            todo.id
        ));
    }
}
