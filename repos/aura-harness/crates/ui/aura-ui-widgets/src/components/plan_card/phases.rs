//! The phases an open plan card groups its to-dos under.
//!
//! A plan's to-dos are stored in its file's frontmatter, written by
//! `create_plan` (`aura-exec-tools`' `plan_tools`): each has an id, its
//! content, a status, an assignee, and since phases were added an
//! optional `phase`, such as `Phase 2: Storage`, that the planner fills
//! in for every step of a phase. The card reads them from the call's
//! arguments, so it shows a plan as it was written.
//!
//! The decision: the explicit `phase` field is how a plan carries its
//! phases, and a `Phase N:` prefix is the fallback for plans written
//! without it.
//!
//! - **Explicit.** When any to-do has a phase, each to-do's phase is its
//!   own, or else the one before it's, so a phase runs on until the next
//!   one starts. To-dos before the first phase have none. Their content
//!   is shown as written.
//! - **Prefix fallback.** Otherwise a to-do whose content starts with
//!   `Phase <N>` (any case, `N` a number with an optional letter, such as
//!   `2` or `2a`) then `:`, `-`, `–`, `—` or `.` starts phase `Phase <N>`,
//!   and shows the rest of its content (all of it when nothing is left).
//!   `Phased rollout` is no phase. A to-do without the prefix runs on in
//!   the phase before it. To-dos before the first prefixed one are the
//!   phase before it when its number is a whole number of 2 or more
//!   (Phase 2's steps, then `Phase 3: ...`), and have none otherwise.
//! - **Flat.** A plan none of whose to-dos has a phase is one untitled
//!   group: the plain list it always was.
//!
//! [`PlanCard::groups`](super::PlanCard::groups) gives the runs of
//! to-dos that share a phase, which the card draws under a header each.

use aura_ui::events::TodoState;

/// One to-do of a plan as its card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlanCardTodo {
    /// What it says, on one line; without its `Phase N:` prefix when that
    /// gave its phase
    pub content: String,
    /// The phase it is listed under, none on a plan without phases
    pub phase: Option<String>,
    /// How it stands, as the call gave it: not started unless it said
    pub state: TodoState,
}

impl PlanCardTodo {
    /// A to-do reading `content`, in no phase, not started.
    #[must_use]
    pub fn new(content: &str) -> Self {
        Self {
            content: content.to_string(),
            phase: None,
            state: TodoState::Pending,
        }
    }
}

/// A run of a plan's to-dos in one phase, or in none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TodoGroup<'a> {
    /// The header it is listed under; none for to-dos of no phase
    pub phase: Option<&'a str>,
    pub todos: &'a [PlanCardTodo],
}

/// `todos` with the phase each is listed under: by their own phases when
/// any has one, else by their `Phase N:` prefixes.
#[must_use]
pub fn with_phases(mut todos: Vec<PlanCardTodo>) -> Vec<PlanCardTodo> {
    if todos.iter().any(|todo| todo.phase.is_some()) {
        let mut current = None;
        for todo in &mut todos {
            if todo.phase.is_some() {
                current.clone_from(&todo.phase);
            } else {
                todo.phase.clone_from(&current);
            }
        }
        return todos;
    }
    let mut current = leading_phase(&todos);
    for todo in &mut todos {
        if let Some((phase, rest)) = phase_prefix(&todo.content) {
            current = Some(phase);
            if !rest.is_empty() {
                todo.content = rest;
            }
        }
        todo.phase.clone_from(&current);
    }
    todos
}

/// The phase of the to-dos before the first one with a `Phase N:`
/// prefix: the phase before it, when `N` is a whole number of 2 or more.
fn leading_phase(todos: &[PlanCardTodo]) -> Option<String> {
    let (first, _) = todos.iter().find_map(|todo| phase_prefix(&todo.content))?;
    let number: u64 = first.strip_prefix("Phase ")?.parse().ok()?;
    (number >= 2).then(|| format!("Phase {}", number - 1))
}

/// The phase `content` starts, `Phase <N>`, and what it says after the
/// prefix, trimmed; `None` when it does not start with one.
fn phase_prefix(content: &str) -> Option<(String, String)> {
    let head = content.get(..5)?;
    if !head.eq_ignore_ascii_case("phase") {
        return None;
    }
    let rest = content.get(5..)?;
    let rest = rest.strip_prefix(char::is_whitespace)?.trim_start();
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits == 0 {
        return None;
    }
    let mut number = rest.get(..digits)?.to_string();
    let mut rest = rest.get(digits..)?;
    if let Some(letter) = rest.chars().next().filter(char::is_ascii_alphabetic) {
        number.push(letter);
        rest = rest.get(1..)?;
    }
    let rest = rest.trim_start();
    let rest = ([':', '-', '–', '—', '.'].iter()).find_map(|sep| rest.strip_prefix(*sep))?;
    Some((format!("Phase {number}"), rest.trim().to_string()))
}

/// The runs of consecutive `todos` that share a phase, in order.
pub(super) fn groups(todos: &[PlanCardTodo]) -> Vec<TodoGroup<'_>> {
    let mut groups = Vec::new();
    let mut start = 0;
    for end in 1..=todos.len() {
        let breaks = match (todos.get(end), todos.get(start)) {
            (Some(next), Some(first)) => next.phase != first.phase,
            _ => true,
        };
        if breaks {
            if let Some(run) = todos.get(start..end) {
                let phase = run.first().and_then(|todo| todo.phase.as_deref());
                groups.push(TodoGroup { phase, todos: run });
            }
            start = end;
        }
    }
    groups
}
