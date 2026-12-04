use super::super::layout::object_rows;
use super::super::model::tests::{by_code, channel, entry, queue, task};
use super::super::model::SwarmSources;
use super::*;
use crate::events::{MergeQueueView, MergeStateView, TaskState, TaskView};
use aura_ui::design::FOLD;

/// The swarm of a channel with worker `a0`, its tasks and its queue.
fn laid(queue: &MergeQueueView, tasks: &[TaskView]) -> (SwarmModel, SwarmLayout) {
    let channel = channel(1, 0);
    let model = SwarmModel::build(&SwarmSources {
        channel: &channel,
        queue: Some(queue),
        tasks,
        agent_of: &by_code,
    });
    let layout = SwarmLayout::build(&model, &object_rows);
    (model, layout)
}

fn spot(layout: &SwarmLayout, key: &SlotKey) -> Spot {
    let rect = layout.slot(key).expect("the slot is shown").rect;
    (f32::from(rect.x), f32::from(rect.y))
}

fn object_of(model: &SwarmModel, layout: &SwarmLayout, key: &SlotKey) -> ObjectKey {
    model.objects[layout.slot(key).expect("shown").object]
        .key
        .clone()
}

struct Stage {
    motion: SlotMotion,
    model: SwarmModel,
    layout: SwarmLayout,
}

impl Stage {
    fn new(queue: &MergeQueueView, tasks: &[TaskView], now: Instant) -> Self {
        let (model, layout) = laid(queue, tasks);
        let mut motion = SlotMotion::default();
        motion.update(&model, &layout, now);
        Self {
            motion,
            model,
            layout,
        }
    }

    fn next(&mut self, queue: &MergeQueueView, tasks: &[TaskView], now: Instant) {
        (self.model, self.layout) = laid(queue, tasks);
        self.motion.update(&self.model, &self.layout, now);
    }

    fn at(&self, key: &SlotKey, now: Instant) -> Spot {
        self.motion
            .slot_place(key, &self.layout, now)
            .expect("shown")
    }
}

#[test]
fn a_merge_goes_from_its_agents_task_to_the_runner_to_main() {
    let t0 = Instant::now();
    let doing = [task("t1", "a0", TaskState::Running)];
    let mut stage = Stage::new(&queue(Vec::new()), &doing, t0);
    let task_key = SlotKey::Task("t1".into());
    let task_spot = spot(&stage.layout, &task_key);
    assert!(!stage.motion.animating(t0));

    // The task is done and its merge queued: it starts where the task was.
    let q1 = SlotKey::Entry("q1".into());
    let t1 = t0 + Duration::from_secs(5);
    let done = [task("t1", "a0", TaskState::Completed)];
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Queued)]),
        &done,
        t1,
    );
    assert_eq!(
        object_of(&stage.model, &stage.layout, &q1),
        ObjectKey::Runner
    );
    let on_runner = spot(&stage.layout, &q1);
    assert_eq!(stage.at(&q1, t1), task_spot, "from the task");
    assert!(stage.motion.animating(t1));
    let half = t1 + FOLD / 2;
    let motion = FoldMotion::starting(t1);
    assert_eq!(
        stage.at(&q1, half),
        (
            motion.between(task_spot.0, on_runner.0, half),
            motion.between(task_spot.1, on_runner.1, half)
        )
    );
    assert_eq!(stage.at(&q1, t1 + FOLD), on_runner);
    assert!(!stage.motion.animating(t1 + FOLD));

    // Running, it stays on the runner: nothing moves.
    let t2 = t1 + Duration::from_secs(1);
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Running)]),
        &done,
        t2,
    );
    assert!(!stage.motion.animating(t2));

    // Landed, it glides from the runner up to main.
    let t3 = t2 + Duration::from_secs(1);
    let mut merged = entry("q1", "A0", MergeStateView::Merged);
    merged.merged = Some("9f8e7d6".into());
    stage.next(&queue(vec![merged]), &done, t3);
    assert_eq!(object_of(&stage.model, &stage.layout, &q1), ObjectKey::Main);
    let on_main = spot(&stage.layout, &q1);
    assert!(on_main.1 < on_runner.1, "main is above");
    assert_eq!(stage.at(&q1, t3), on_runner);
    assert_eq!(stage.at(&q1, t3 + FOLD), on_main);
}

#[test]
fn a_failed_merge_goes_back_to_its_agent() {
    let t0 = Instant::now();
    let q1 = SlotKey::Entry("q1".into());
    let mut stage = Stage::new(
        &queue(vec![entry("q1", "A0", MergeStateView::Running)]),
        &[],
        t0,
    );
    let on_runner = spot(&stage.layout, &q1);
    let t1 = t0 + Duration::from_secs(1);
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Failed)]),
        &[],
        t1,
    );
    assert_eq!(
        object_of(&stage.model, &stage.layout, &q1),
        ObjectKey::Agent("a0".into())
    );
    assert_eq!(stage.at(&q1, t1), on_runner);
    assert_eq!(stage.at(&q1, t1 + FOLD), spot(&stage.layout, &q1));
}

#[test]
fn a_new_merge_with_no_task_just_gone_comes_from_its_agent() {
    let t0 = Instant::now();
    let mut stage = Stage::new(&queue(Vec::new()), &[], t0);
    let t1 = t0 + Duration::from_secs(1);
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Queued)]),
        &[],
        t1,
    );
    // Where the agent is now, below the runner the merge grew.
    let agent = stage
        .layout
        .rect_of(&ObjectKey::Agent("a0".into()))
        .unwrap();
    let q1 = SlotKey::Entry("q1".into());
    assert_eq!(
        stage.at(&q1, t1),
        (f32::from(agent.x + 1), f32::from(agent.y + SLOT_TOP))
    );
}

#[test]
fn nothing_moves_on_the_first_layout_or_for_a_new_task() {
    let t0 = Instant::now();
    let mut stage = Stage::new(
        &queue(vec![entry("q1", "A0", MergeStateView::Merged)]),
        &[],
        t0,
    );
    assert!(!stage.motion.animating(t0), "first layout");
    let t1 = t0 + Duration::from_secs(1);
    let doing = [task("t9", "a0", TaskState::Open)];
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Merged)]),
        &doing,
        t1,
    );
    assert!(!stage.motion.animating(t1), "a task appears in place");

    stage.motion.reset();
    stage.next(
        &queue(vec![entry("q1", "A0", MergeStateView::Failed)]),
        &doing,
        t1,
    );
    assert!(!stage.motion.animating(t1), "reset: first layout again");
}
