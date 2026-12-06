//! What each box of the pipeline ([`super`]) says: its title and its
//! slots, two rows each, as an agent's.
//!
//! ```text
//!  ╭─ aura/footer-rus3 ───────────────╮   ╭─ leaf 2 · checking ──────────────╮
//!  │ ⠋  q17 a1b2c3d           testing │   │ ⠋  q17 aura/footer-rus3 checking │
//!  │      RUS3 · build 42% · leaf 2 … │   │      RUS3 · build 42%            │
//!  ╰──────────────────────────────────╯   ╰──────────────────────────────────╯
//! ```

use super::super::super::merge::{badge_of, MergeBadge};
use super::super::super::tree::SwarmTree;
use super::super::model::{Machine, MachineKind, RunnerSource, Slot, SlotFill, SlotState};
use super::{PipelineSources, LANDINGS, QUEUE_KEY, QUEUE_NAME, SHOWN, TARGET_KEY};
use crate::events::{
    InstancePlace, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView,
};

/// What a branch's row says of one the queue never saw.
pub const NOT_SHIPPED: &str = "not shipped";

/// Which box an entry's slot is in.
#[derive(Clone, Copy)]
enum Look {
    /// Its branch's: the branch is the title, so the slot names its
    /// commit and says where the queue has it
    Branch,
    /// A leaf's or the runner's: the box is where it is, so the slot
    /// names its branch
    Held,
}

/// The slots of the box of a branch: one per entry of `entries`, else
/// one saying the agents `nodes` of `tree` have not shipped it.
pub(super) fn branch_slots(
    from: &PipelineSources<'_>,
    tree: &SwarmTree,
    (nodes, entries): (&[usize], &[&MergeEntryView]),
) -> Vec<Slot> {
    if !entries.is_empty() {
        return (entries.iter())
            .map(|entry| entry_slot(from, entry, Look::Branch))
            .collect();
    }
    let codes: Vec<&str> = (nodes.iter())
        .filter_map(|&node| tree.nodes.get(node))
        .map(|node| node.code.as_deref().unwrap_or(&node.who))
        .collect();
    let line = "not in the merge queue yet".to_owned();
    vec![Slot {
        code: codes.join(" "),
        word: Some(NOT_SHIPPED.to_owned()),
        ..Slot::of(SlotFill::Note { line }, SlotState::Empty)
    }]
}

/// The box of leaf `leaf` (from 0), holding `held`.
pub(super) fn leaf_box(
    from: &PipelineSources<'_>,
    leaf: usize,
    held: &[&MergeEntryView],
) -> Machine {
    let name = format!("leaf {}", leaf + 1);
    let mut machine = Machine::new(MachineKind::Leaf, format!("leaf:{leaf}"), name);
    machine.status = Some(leaf_status(held).to_owned());
    machine.slots = listed(from, held);
    if machine.slots.is_empty() {
        machine.slots.push(Slot {
            who: "no entries".to_owned(),
            word: Some("idle".to_owned()),
            ..part_of_runner()
        });
    }
    machine
}

/// What a leaf holding `held` does: it narrows a failed chain down, it
/// checks one, every entry passed, some wait, or it holds none.
fn leaf_status(held: &[&MergeEntryView]) -> &'static str {
    let at = |want: TreeAtView| {
        (held.iter()).filter(move |entry| entry.place.is_some_and(|place| place.at == want))
    };
    if at(TreeAtView::Narrowing).next().is_some() {
        "narrowing"
    } else if at(TreeAtView::Checking).next().is_some() {
        "checking"
    } else if held.is_empty() {
        "idle"
    } else if at(TreeAtView::Passed).count() == held.len() {
        "passed"
    } else {
        "waiting"
    }
}

/// The box of the queue's runner: `runner`'s machine in the cloud, else
/// the queue on this computer. Its slot says what it does with the
/// entries `here` and how many more wait (`waiting`), over `leaves`
/// leaves when it has a tree; the entries follow.
pub(super) fn runner_box(
    from: &PipelineSources<'_>,
    runner: Option<&RunnerSource>,
    leaves: usize,
    (here, waiting): (&[&MergeEntryView], usize),
) -> Machine {
    let line = runner_line(from, leaves, (here, waiting));
    let local = || {
        let mut machine = Machine::new(
            MachineKind::Queue,
            QUEUE_KEY.to_owned(),
            QUEUE_NAME.to_owned(),
        );
        machine.status = Some(InstancePlace::Local.label().to_owned());
        machine
    };
    let mut machine = match runner.map(|runner| &runner.place) {
        Some(InstancePlace::Cloud { machine: name }) => {
            let key = format!("runner:{name}");
            let mut machine = Machine::new(MachineKind::Runner, key, name.clone());
            machine.status = runner.map(|runner| runner.state.label().to_owned());
            machine
        }
        Some(InstancePlace::Local) | None => local(),
    };
    let testing = here.iter().any(|e| e.state == MergeStateView::Running);
    machine.slots.push(runner.map_or_else(
        || {
            let state = if testing {
                SlotState::Working
            } else {
                SlotState::Idle
            };
            Slot {
                who: "runner".to_owned(),
                ..Slot::of(SlotFill::Runner { line: line.clone() }, state)
            }
        },
        |runner| runner.slot(line.clone()),
    ));
    machine.slots.extend(listed(from, here));
    machine
}

/// What the runner's slot says: `root of 4 leaves`, `testing build 42%`
/// or `testing 4 together · build 42%`, and `3 queued`.
fn runner_line(
    from: &PipelineSources<'_>,
    leaves: usize,
    (here, waiting): (&[&MergeEntryView], usize),
) -> String {
    let mut parts = Vec::new();
    if leaves > 0 {
        parts.push(format!("root of {leaves} leaves"));
    }
    let testing: Vec<&&MergeEntryView> = (here.iter())
        .filter(|entry| entry.state == MergeStateView::Running)
        .collect();
    let progress = (testing.first()).and_then(|entry| progress_of(from.queue, entry, from.now));
    match (testing.len(), progress) {
        (0, _) => {}
        (1, Some(progress)) => parts.push(format!("testing {progress}")),
        (1, None) => parts.push("testing".to_owned()),
        (count, Some(progress)) => parts.push(format!("testing {count} together · {progress}")),
        (count, None) => parts.push(format!("testing {count} together")),
    }
    if waiting > 0 {
        parts.push(format!("{waiting} queued"));
    }
    if parts.is_empty() {
        return "nothing to land".to_owned();
    }
    parts.join(" · ")
}

/// The box of the branch the queue lands on: how it stands, then its
/// newest landings among `entries`.
pub(super) fn target_box(from: &PipelineSources<'_>, entries: &[&MergeEntryView]) -> Machine {
    let queue = from.queue;
    let mut machine = Machine::new(
        MachineKind::Target,
        TARGET_KEY.to_owned(),
        queue.target.clone(),
    );
    let first_line = |text: &str| text.lines().next().unwrap_or_default().trim().to_owned();
    let open = (entries.iter())
        .filter(|entry| super::is_open(entry))
        .count();
    let (state, word, line) = match (&queue.broken, &queue.paused) {
        (Some(why), _) => (SlotState::Failed, "broken", first_line(why)),
        (None, Some(why)) => (SlotState::Held, "held", first_line(why)),
        (None, None) if open == 0 => (SlotState::Idle, "open", "nothing on the way".to_owned()),
        (None, None) => (SlotState::Idle, "open", format!("{open} on the way")),
    };
    machine.slots.push(Slot {
        who: repo_name(queue),
        word: Some(word.to_owned()),
        ..Slot::of(SlotFill::Target { line }, state)
    });
    let mut landed: Vec<&MergeEntryView> = (entries.iter().copied())
        .filter(|entry| entry.state == MergeStateView::Merged)
        .collect();
    landed.sort_by(|a, b| b.finished_at.cmp(&a.finished_at));
    for entry in landed.into_iter().take(LANDINGS) {
        machine.slots.push(landing_slot(from.now, entry));
    }
    machine
}

/// A landing: the entry and its agent, how long ago it landed, and
/// under them the commit the target moved to and its branch.
fn landing_slot(now: i64, entry: &MergeEntryView) -> Slot {
    let commit = entry.merged.as_deref().unwrap_or(&entry.head);
    let line = [commit, entry.branch.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let fill = SlotFill::Entry {
        id: entry.id.clone(),
        line,
    };
    Slot {
        code: entry.id.clone(),
        who: entry.agent.clone().unwrap_or_default().trim().to_owned(),
        word: Some(ago(now, entry.finished_at.as_deref())),
        ..Slot::of(fill, SlotState::Landed)
    }
}

/// `owner/name` of the repo of `queue` on GitHub, else its folder's name.
fn repo_name(queue: &MergeQueueView) -> String {
    let web = queue.web.as_deref().map(|web| web.trim_end_matches('/'));
    if let Some(name) = web.and_then(|web| web.strip_prefix("https://github.com/")) {
        return name.to_owned();
    }
    let folder = queue.repo.trim_end_matches(['/', '\\']);
    folder
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(folder)
        .to_owned()
}

/// How long before `now` (Unix seconds) the RFC 3339 time `at` was:
/// `now`, `3m ago`, `2h ago`, `4d ago`; nothing when it is unknown.
fn ago(now: i64, at: Option<&str>) -> String {
    let Some(then) = at.and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()) else {
        return String::new();
    };
    match now.saturating_sub(then.timestamp()).max(0) {
        0..=59 => "now".to_owned(),
        secs @ 60..=3_599 => format!("{}m ago", secs / 60),
        secs @ 3_600..=86_399 => format!("{}h ago", secs / 3_600),
        secs => format!("{}d ago", secs / 86_400),
    }
}

/// The slots of the first [`SHOWN`] of `entries`, then `+N more`.
fn listed(from: &PipelineSources<'_>, entries: &[&MergeEntryView]) -> Vec<Slot> {
    let mut slots: Vec<Slot> = (entries.iter().take(SHOWN))
        .map(|entry| entry_slot(from, entry, Look::Held))
        .collect();
    if entries.len() > SHOWN {
        slots.push(Slot {
            who: format!("+{} more", entries.len() - SHOWN),
            word: Some(String::new()),
            ..part_of_runner()
        });
    }
    slots
}

/// A slot that stands for a part of the runner, and opens its panel.
const fn part_of_runner() -> Slot {
    let line = String::new();
    Slot::of(SlotFill::Runner { line }, SlotState::Empty)
}

/// The slot of `entry` in a box that looks at it as `look`.
fn entry_slot(from: &PipelineSources<'_>, entry: &MergeEntryView, look: Look) -> Slot {
    let (state, word) = match entry.state {
        MergeStateView::Running => (SlotState::Working, "testing"),
        MergeStateView::Queued if entry.parked => (SlotState::Held, "parked"),
        MergeStateView::Queued => (SlotState::Idle, "queued"),
        MergeStateView::Failed => (SlotState::Failed, "failed"),
        MergeStateView::Merged => (SlotState::Landed, "landed"),
        MergeStateView::Superseded => (SlotState::Empty, "superseded"),
    };
    let place = entry.place.filter(|_| super::is_open(entry));
    let agent = (entry.agent.as_deref().map(str::trim))
        .filter(|agent| !agent.is_empty())
        .map(str::to_owned);
    let what = progress_of(from.queue, entry, from.now);
    let (who, word, said) = match look {
        Look::Branch => (
            &entry.head,
            word,
            [agent, what, place.map(|place| place_words(&place))],
        ),
        Look::Held => (
            &entry.branch,
            place.map_or(word, |place| at_word(place.at)),
            [agent, what, None],
        ),
    };
    let fill = SlotFill::Entry {
        id: entry.id.clone(),
        line: said.into_iter().flatten().collect::<Vec<_>>().join(" · "),
    };
    Slot {
        code: entry.id.clone(),
        who: who.clone(),
        word: Some(word.to_owned()),
        ..Slot::of(fill, state)
    }
}

/// How far `entry` is, without its state: `build 42%` under test, `#2 in
/// line` waiting, and why it failed.
fn progress_of(queue: &MergeQueueView, entry: &MergeEntryView, now: i64) -> Option<String> {
    let said = match badge_of(queue, entry, now)? {
        badge @ MergeBadge::Testing { .. } => {
            let label = badge.label();
            label.trim_start_matches("testing").trim().to_owned()
        }
        MergeBadge::Queued { place: Some(place) } => format!("#{place} in line"),
        MergeBadge::Failed => {
            let detail = entry.detail.as_deref().unwrap_or_default();
            detail.lines().next().unwrap_or_default().trim().to_owned()
        }
        MergeBadge::Queued { place: None } | MergeBadge::Parked | MergeBadge::Landed => {
            String::new()
        }
    };
    (!said.is_empty()).then_some(said)
}

/// Where the tree has an entry, on its branch's row: `leaf 2 checking`,
/// `at the root`, `waits for a leaf`.
fn place_words(place: &TreePlaceView) -> String {
    match (place.leaf, place.at) {
        (_, TreeAtView::Root | TreeAtView::Alone) => place.at.word().to_owned(),
        (Some(leaf), at) => format!("leaf {} {}", leaf + 1, at.word()),
        (None, TreeAtView::Waiting) => "waits for a leaf".to_owned(),
        (None, at) => at.word().to_owned(),
    }
}

/// How far an entry got, as the one word at the end of its row in the
/// box that holds it.
const fn at_word(at: TreeAtView) -> &'static str {
    match at {
        TreeAtView::Root => "root",
        other => other.word(),
    }
}
