use super::*;
use crate::events::{AgentSummary, ChannelSummary, MergeEntryView, MergeStateView, TaskState};

pub(crate) fn agent(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        code: Some(id.to_uppercase()),
        ..AgentSummary::default()
    }
}

pub(crate) fn channel(active: usize, archived: usize) -> ChannelSummary {
    let mut members = vec![agent("co", "coordinator")];
    members.extend((0..active).map(|at| agent(&format!("a{at}"), &format!("worker {at}"))));
    ChannelSummary {
        id: "c1".into(),
        coordinator_id: "co".into(),
        members,
        archived_members: (0..archived)
            .map(|at| AgentSummary {
                archived_at_ms: Some(at as u64),
                ..agent(&format!("z{at}"), &format!("done {at}"))
            })
            .collect(),
        ..ChannelSummary::default()
    }
}

pub(crate) fn entry(id: &str, agent: &str, state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        id: id.into(),
        branch: format!("aura/{id}"),
        head: format!("{id}abc"),
        agent: Some(agent.into()),
        state,
        queued_at: "2026-01-01T00:00:00Z".into(),
        ..MergeEntryView::default()
    }
}

pub(crate) fn queue(entries: Vec<MergeEntryView>) -> MergeQueueView {
    MergeQueueView {
        target: "main".into(),
        repo: "/src/zode".into(),
        entries,
        ..MergeQueueView::default()
    }
}

pub(crate) fn task(id: &str, agent: &str, state: TaskState) -> TaskView {
    TaskView {
        id: id.into(),
        title: format!("do {id}"),
        state,
        agent_id: agent.into(),
        ..TaskView::default()
    }
}

/// An agent label is its code: `A0` is `a0`; an empty one is no one.
pub(crate) fn by_code(label: &str) -> Option<String> {
    (!label.is_empty()).then(|| label.to_lowercase())
}

fn build(
    channel: &ChannelSummary,
    queue: Option<&MergeQueueView>,
    tasks: &[TaskView],
) -> SwarmModel {
    SwarmModel::build(&SwarmSources {
        channel,
        queue,
        tasks,
        agent_of: &by_code,
    })
}

#[test]
fn the_levels_go_archived_active_runner_main_and_parents_are_one_up() {
    let channel = channel(2, 3);
    let model = build(&channel, None, &[]);
    let levels: Vec<Level> = model.objects.iter().map(|object| object.level).collect();
    let mut sorted = levels.clone();
    sorted.sort();
    assert_eq!(levels, sorted, "bottom up");
    assert_eq!(model.level(Level::Archived).count(), 3);
    assert_eq!(model.level(Level::Active).count(), 3, "the coordinator too");
    assert_eq!(model.level(Level::Runner).count(), 1);
    assert_eq!(model.level(Level::Main).count(), 1);
    for object in &model.objects {
        let Some(parent) = &object.parent else {
            assert_eq!(object.level, Level::Main);
            continue;
        };
        let parent = model.object(parent).expect("the parent is in the swarm");
        assert_eq!(Some(parent.level), object.level.above(), "{object:?}");
    }
    let archived = model.level(Level::Archived).next().unwrap();
    assert_eq!(archived.parent, Some(ObjectKey::Agent("co".into())));
}

#[test]
fn system_members_and_subagents_are_not_agents_of_the_swarm() {
    let mut channel = channel(1, 0);
    channel.members.push(AgentSummary {
        system: Some(crate::events::ProgrammedAgent::MergeRunner),
        ..agent("mq", "merge-runner")
    });
    channel.members.push(AgentSummary {
        depth: 1,
        ..agent("sub", "a subagent")
    });
    let model = build(&channel, None, &[]);
    let active: Vec<&str> = model
        .level(Level::Active)
        .map(|o| o.title.as_str())
        .collect();
    assert_eq!(active, ["coordinator", "worker 0"]);
}

#[test]
fn only_the_newest_archived_agents_are_shown_and_the_rest_counted() {
    let channel = channel(0, ARCHIVED_SHOWN + 5);
    let model = build(&channel, None, &[]);
    let archived: Vec<&SwarmObject> = model.level(Level::Archived).collect();
    assert_eq!(archived.len(), ARCHIVED_SHOWN + 1);
    assert_eq!(archived[0].key, ObjectKey::MoreArchived);
    assert_eq!(archived[0].title, "+5 archived");
    assert_eq!(archived[1].title, "done 5", "the oldest shown");
    assert_eq!(archived.last().unwrap().title, "done 16");
    assert_eq!(model.archived, ARCHIVED_SHOWN + 5);
}

#[test]
fn objects_say_what_they_are_doing() {
    let mut channel = channel(1, 0);
    channel.members[1].running = true;
    let queue = queue(vec![
        entry("q1", "A0", MergeStateView::Running),
        entry("q2", "A0", MergeStateView::Queued),
        entry("q3", "A0", MergeStateView::Merged),
    ]);
    let tasks = [
        task("t1", "co", TaskState::Running),
        task("t2", "co", TaskState::Open),
        task("t3", "co", TaskState::Completed),
    ];
    let model = build(&channel, Some(&queue), &tasks);
    let says = |key: ObjectKey| {
        let object = model.object(&key).unwrap();
        (object.subtitle.clone(), object.standing)
    };
    assert_eq!(
        says(ObjectKey::Agent("co".into())),
        ("CO · 2 tasks".into(), Standing::Idle)
    );
    assert_eq!(
        says(ObjectKey::Agent("a0".into())),
        ("A0 · working".into(), Standing::Busy)
    );
    assert_eq!(
        says(ObjectKey::Runner),
        ("1 running · 1 queued".into(), Standing::Busy)
    );
    assert_eq!(says(ObjectKey::Main), ("1 landed".into(), Standing::Idle));
    assert_eq!(
        build(&channel, None, &[])
            .object(&ObjectKey::Runner)
            .unwrap()
            .subtitle,
        "no queue yet"
    );
}

/// `a0`'s merges: one waiting, one running, one failed, two landed and
/// one superseded.
fn busy_queue() -> MergeQueueView {
    let landed = |id: &str, day: u8| MergeEntryView {
        merged: Some(format!("{id}sha")),
        finished_at: Some(format!("2026-01-0{day}T00:00:00Z")),
        ..entry(id, "A0", MergeStateView::Merged)
    };
    queue(vec![
        entry("q7", "A0", MergeStateView::Queued),
        entry("q6", "A0", MergeStateView::Running),
        entry("q5", "A0", MergeStateView::Failed),
        landed("q4", 2),
        landed("q3", 1),
        entry("q2", "A0", MergeStateView::Superseded),
    ])
}

#[test]
fn each_piece_of_work_sits_where_it_is_now() {
    use super::super::slots::{SlotKey, SlotState};
    let channel = channel(1, 0);
    let queue = busy_queue();
    let tasks = [
        task("t1", "a0", TaskState::Open),
        task("t2", "a0", TaskState::Running),
        task("t3", "a0", TaskState::Completed),
    ];
    let model = build(&channel, Some(&queue), &tasks);
    let keys = |key: ObjectKey| -> Vec<(SlotKey, SlotState)> {
        let object = model.object(&key).unwrap();
        object
            .slots
            .iter()
            .map(|slot| (slot.key.clone(), slot.state))
            .collect()
    };
    let entry = |id: &str| SlotKey::Entry(id.into());
    assert_eq!(
        keys(ObjectKey::Agent("a0".into())),
        [
            (entry("q5"), SlotState::Failed),
            (SlotKey::Task("t2".into()), SlotState::Running),
            (SlotKey::Task("t1".into()), SlotState::Waiting),
        ],
        "failed merges back with the agent, then its open tasks, running first"
    );
    assert_eq!(
        keys(ObjectKey::Runner),
        [
            (entry("q6"), SlotState::Running),
            (entry("q7"), SlotState::Waiting)
        ]
    );
    assert_eq!(
        keys(ObjectKey::Main),
        [
            (entry("q4"), SlotState::Merged),
            (entry("q3"), SlotState::Merged)
        ],
        "newest landed first; superseded nowhere"
    );
    let main = model.object(&ObjectKey::Main).unwrap();
    assert_eq!(main.slots[0].label, "q4sha aura/q4");
    assert_eq!(main.slots[0].owner.as_deref(), Some("a0"));
}
