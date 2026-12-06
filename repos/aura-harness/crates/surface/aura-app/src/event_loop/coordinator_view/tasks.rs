//! `channel_tasks`: a coordinator's read-only view of its channel's
//! tasks, as the to-do drawer shows them, and where each member is in the
//! software factory.

use crate::event_loop::factory::Stage;
use aura_ui::events::TaskView;
use serde_json::{json, Value};

/// Tasks `channel_tasks` lists when it is asked for no `limit`.
pub(crate) const DEFAULT_LIMIT: usize = 40;
/// Most tasks it lists.
pub(crate) const MAX_LIMIT: usize = 200;

/// One member, for `channel_tasks`.
#[derive(Debug, Clone)]
pub(crate) struct MemberStage {
    /// Its hex id
    pub agent: String,
    /// Its name (its code, `RUS207 rust-engineer #207`)
    pub name: String,
    /// Where it is in the factory; `None` when not in it
    pub stage: Option<Stage>,
    /// The plan it builds, or built last
    pub plan: Option<String>,
    /// How many of that plan's steps are done, of how many, as the hub
    /// follows them for a cloud member; `None` leaves it to the task
    /// building the plan
    pub progress: Option<(usize, usize)>,
    /// Its unshipped work: commits ahead, dirty files, last checkpoint,
    /// at risk (`checkpoints::work_json`)
    pub work: Option<Value>,
}

/// What a stage is called.
#[must_use]
pub(crate) const fn stage_name(stage: Option<Stage>) -> &'static str {
    match stage {
        Some(Stage::Assigned) => "assigned",
        Some(Stage::Planning) => "planning",
        Some(Stage::Reviewing) => "reviewing",
        Some(Stage::Building) => "building",
        Some(Stage::Shipping) => "shipping",
        None => "idle",
    }
}

/// `task` as `channel_tasks` lists it.
fn task_json(task: &TaskView) -> Value {
    let (done, total) = task.progress();
    json!({
        "id": task.id,
        "title": task.title,
        "state": task.state,
        "agent": task.agent_name,
        "assignee": task.assignee,
        "plan": task.plan,
        "plan_todo": task.plan_todo,
        "done": done,
        "total": total,
        "updated_ms": task.updated_ms,
    })
}

/// The channel's `tasks` (newest first, as its drawer shows them) cut to
/// `limit`, and each of `members` with its stage, its plan and that
/// plan's progress, read from the task that builds it.
#[must_use]
pub(crate) fn channel_tasks(tasks: &[TaskView], members: &[MemberStage], limit: usize) -> Value {
    let limit = limit.clamp(1, MAX_LIMIT);
    let members: Vec<Value> = members
        .iter()
        .map(|member| {
            let building = member.plan.as_deref().and_then(|plan| {
                tasks.iter().find(|task| {
                    task.agent_id == member.agent && task.plan.as_deref() == Some(plan)
                })
            });
            let progress = member
                .progress
                .or_else(|| building.map(TaskView::progress))
                .map(|(done, total)| json!({"done": done, "total": total}));
            json!({
                "agent": member.name,
                "stage": stage_name(member.stage),
                "plan": member.plan,
                "progress": progress,
                "work": member.work,
            })
        })
        .collect();
    json!({
        "tasks": tasks.iter().take(limit).map(task_json).collect::<Vec<_>>(),
        "more": tasks.len().saturating_sub(limit),
        "members": members,
    })
}
