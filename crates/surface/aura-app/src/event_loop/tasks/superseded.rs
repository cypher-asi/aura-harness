//! Closing an agent's requests a later one superseded.
//!
//! Every message an agent gets opens a request task (see
//! [`TaskBoard::begin_request`]). One that ends open (its turn wrote a
//! todo list it never finished, or was cut off) stays open in the channel's
//! drawer after the work moved on, as a stale task. When a later request
//! of the same agent ends well, the earlier ones it left open are settled,
//! their unfinished items cancelled: closed, not done, unless every item
//! is proved done, by its own proof or the same item proved in the newest
//! list. Only requests the agent's own messages opened are touched; a task
//! another agent handed it (a spawn, a handed task) has a parent and
//! settles with that.

use super::*;

impl TaskBoard {
    /// Close the requests `agent` left open in its workspace before `keep`,
    /// the one its turn just ended well. Returns how many it closed.
    pub(crate) async fn close_superseded(&self, agent: AgentId, keep: &str) -> usize {
        let (workspace, dir, newest) = {
            let board = lock(&self.board);
            let Some(current) = board.current.get(&agent) else {
                return 0;
            };
            let workspace = current.workspace.clone();
            let dir = tasks_dir(&board.aside, &workspace);
            (workspace, dir, current.record.view.items.clone())
        };
        let closed = close_in(&dir, &agent.to_hex(), (keep, &newest), now_ms());
        let count = closed.len();
        for view in closed {
            self.show((workspace.clone(), view)).await;
        }
        count
    }
}

/// Settle the requests of `agent` (hex) in `dir` that are still open, but
/// for `keep`, the request whose list is `newest`, at `now`, saving each;
/// returns them.
pub(super) fn close_in(
    dir: &Path,
    agent: &str,
    (keep, newest): (&str, &[TodoView]),
    now: u64,
) -> Vec<TaskView> {
    let mut closed = Vec::new();
    for mut record in load_from(dir) {
        if !superseded(&record.view, agent, keep) {
            continue;
        }
        settle(&mut record.view, newest, now);
        super::board::keep(dir, &record);
        closed.push(record.view);
    }
    closed
}

/// Whether `view` is one of `agent`'s own requests other than `keep`
/// still left open.
fn superseded(view: &TaskView, agent: &str, keep: &str) -> bool {
    view.agent_id == agent
        && view.id != keep
        && view.parent.is_none()
        && view.state == TaskState::Open
}

/// Settle `view` at `now`: done when every item is proved, by its own
/// proof or the same item's in `newest`, else closed; the unfinished items
/// are cancelled either way.
fn settle(view: &mut TaskView, newest: &[TodoView], now: u64) {
    super::stale::prove_from(&mut view.items, newest);
    super::stale::close_unfinished(&mut view.items);
    view.state = settled(&view.items);
    view.updated_ms = now;
}
