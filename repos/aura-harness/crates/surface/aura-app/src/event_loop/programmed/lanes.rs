//! A merge leader's lanes as merge runners' instances: one per lane its
//! queue's view names, on an entry it holds (`lane`) or as a lane's tip
//! waiting to land on the target (`aura-lane/<name>`). A lane runs where
//! its leader does.
//!
//! Pure, as [`super::runner`]: the table feeds it the leader's instance
//! and its queue's view, and keeps what it returns.

use aura_ui::events::{
    InstanceState, MergeEntryView, MergeQueueView, MergeStateView, ProgrammedAgent,
    ProgrammedInstance,
};
use std::collections::BTreeMap;

/// What every lane's branch starts with.
const LANE_PREFIX: &str = "aura-lane/";

/// The key of lane `name`'s instance under the leader keyed `leader`.
pub(super) fn lane_key(leader: &str, name: &str) -> String {
    format!("{leader}#lane:{name}")
}

/// Each lane of `view`, the queue `leader` leads, as its instance (with
/// no code yet), by name.
pub(super) fn lane_instances(
    leader: &ProgrammedInstance,
    view: &MergeQueueView,
) -> Vec<ProgrammedInstance> {
    let mut lanes: BTreeMap<&str, Lane<'_>> = BTreeMap::new();
    for entry in &view.entries {
        if let Some(name) = entry.lane.as_deref() {
            lanes.entry(name).or_default().entries.push(entry);
        } else if let Some(name) = entry.branch.strip_prefix(LANE_PREFIX) {
            let lane = lanes.entry(name).or_default();
            if !matches!(entry.state, MergeStateView::Merged | MergeStateView::Failed) {
                lane.tip = Some(entry);
            }
        }
    }
    lanes
        .into_iter()
        .map(|(name, lane)| instance(leader, &view.target, name, &lane))
        .collect()
}

#[derive(Default)]
struct Lane<'v> {
    /// Its entries, oldest first
    entries: Vec<&'v MergeEntryView>,
    /// Its tip's entry on the target, while it waits or lands
    tip: Option<&'v MergeEntryView>,
}

fn instance(
    leader: &ProgrammedInstance,
    target: &str,
    name: &str,
    lane: &Lane<'_>,
) -> ProgrammedInstance {
    let key = lane_key(&leader.key, name);
    let label = format!("{} lane {name}", leader.label);
    let mut instance = ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "", &key, &label);
    let count = |state| lane.entries.iter().filter(|e| e.state == state).count();
    let running: Vec<&str> = lane
        .entries
        .iter()
        .filter(|entry| entry.state == MergeStateView::Running)
        .map(|entry| entry.id.as_str())
        .collect();
    let queued = match count(MergeStateView::Queued) {
        0 => String::new(),
        queued => format!(" · {queued} queued"),
    };
    let tip = lane.tip.map(|tip| match tip.state {
        MergeStateView::Running => format!(" · tip {} landing on {target}", tip.id),
        _ => format!(" · tip {} waits on {target}", tip.id),
    });
    instance.title = match running.as_slice() {
        [] => format!("Lane {name}{queued}{}", tip.unwrap_or_default()),
        [one] => format!("Lane {name}: {one} under test{queued}"),
        many => format!("Lane {name}: batch of {} under test{queued}", many.len()),
    };
    instance.state = if running.is_empty() {
        InstanceState::Idle
    } else {
        InstanceState::Running
    };
    instance.place = leader.place.clone();
    instance.channels.clone_from(&leader.channels);
    instance.log.clone_from(&leader.log);
    instance
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, branch: &str, lane: Option<&str>, state: MergeStateView) -> MergeEntryView {
        MergeEntryView {
            id: id.to_string(),
            branch: branch.to_string(),
            lane: lane.map(str::to_string),
            state,
            ..MergeEntryView::default()
        }
    }

    #[test]
    fn each_lane_of_the_leaders_queue_is_a_merge_runner() {
        let leader =
            ProgrammedInstance::new(ProgrammedAgent::MergeLeader, "MLE1", "/r/.git", "aura");
        let view = MergeQueueView {
            target: "main".to_string(),
            entries: vec![
                entry("q1", "aura/a-ABC1", Some("ui"), MergeStateView::Running),
                entry("q2", "aura/b-ABC2", Some("ui"), MergeStateView::Queued),
                entry("q3", "aura/c-ABC3", Some("exec"), MergeStateView::Merged),
                entry("q4", "aura-lane/exec", None, MergeStateView::Queued),
                entry("q5", "aura/d-ABC4", None, MergeStateView::Queued),
            ],
            ..MergeQueueView::default()
        };
        let lanes = lane_instances(&leader, &view);
        let shown: Vec<(&str, &str, InstanceState)> = lanes
            .iter()
            .map(|lane| (lane.key.as_str(), lane.title.as_str(), lane.state))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "/r/.git#lane:exec",
                    "Lane exec · tip q4 waits on main",
                    InstanceState::Idle
                ),
                (
                    "/r/.git#lane:ui",
                    "Lane ui: q1 under test · 1 queued",
                    InstanceState::Running
                ),
            ]
        );
        assert!(lanes
            .iter()
            .all(|lane| lane.agent == ProgrammedAgent::MergeRunner));
    }
}
