use super::*;
use crate::events::{
    FactoryStage, MemberFactoryView, MergeEntryView, MergeQueueView, MergeStateView,
    ProgrammedAgent,
};
use crate::member_card::MemberTaskView;

pub(crate) fn agent(id: &str, depth: usize, definition: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: id.to_string(),
        code: Some(id.to_uppercase()),
        definition: definition.map(str::to_string),
        depth,
        ..AgentSummary::default()
    }
}

/// `#zode`, coordinated by `co`: a lead `le` running `r1` (building, with
/// a subagent `s1`) and `r2` (its task done), a member `r3` held on its
/// sign-in with a subagent `s2`, the merge runner, and two archived
/// members.
pub(crate) fn channel() -> ChannelSummary {
    let engineer = Some("rust-engineer");
    let r1 = AgentSummary {
        running: true,
        factory: Some(MemberFactoryView {
            step: None,
            stage: FactoryStage::Building,
            progress: Some((2, 5)),
        }),
        task: Some(task("Footer", false)),
        ..agent("r1", 1, engineer)
    };
    let r2 = AgentSummary {
        task: Some(task("Header", true)),
        ..agent("r2", 1, engineer)
    };
    let r3 = AgentSummary {
        waiting_for_sign_in: true,
        ..agent("r3", 0, engineer)
    };
    let runner = AgentSummary {
        system: Some(ProgrammedAgent::MergeRunner),
        ..agent("mr", 0, None)
    };
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode website".into(),
        coordinator_id: "co".into(),
        members: vec![
            agent("co", 0, Some("coordinator")),
            agent("le", 0, Some(LEAD_DEFINITION)),
            r1,
            agent("s1", 2, None),
            r2,
            r3,
            agent("s2", 1, None),
            runner,
        ],
        archived_members: vec![agent("z1", 0, engineer), agent("z2", 0, engineer)],
        ..ChannelSummary::default()
    }
}

pub(crate) fn task(title: &str, done: bool) -> MemberTaskView {
    MemberTaskView {
        title: title.into(),
        description: String::new(),
        done,
    }
}

/// An agent label is its code: `R1` is `r1`.
pub(crate) fn by_code(label: &str) -> Option<String> {
    (!label.is_empty()).then(|| label.to_lowercase())
}

/// A merge entry of `agent`'s, by its code.
pub(crate) fn entry(id: &str, agent: &str, state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        id: id.into(),
        branch: format!("aura/{id}"),
        agent: Some(agent.to_uppercase()),
        state,
        queued_at: "2026-01-01T00:00:00Z".into(),
        ..MergeEntryView::default()
    }
}

/// What the app knows live: the running flag is working, and `r1` has
/// three of four todos done.
fn live(member: &AgentSummary) -> AgentLive {
    AgentLive {
        working: member.running,
        cloud: false,
        queued: usize::from(member.id == "r1"),
        todos: (member.id == "r1").then_some((3, 4)),
    }
}

fn build(channel: &ChannelSummary, queue: Option<&MergeQueueView>) -> SwarmTree {
    SwarmTree::build(&TreeSources {
        channel,
        queue,
        now: 1_000,
        agent_of: &by_code,
        live: &live,
    })
}

fn node<'a>(tree: &'a SwarmTree, id: &str) -> &'a SwarmNode {
    tree.nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

fn id_of(tree: &SwarmTree, at: usize) -> &str {
    &tree.nodes[at].id
}

#[test]
fn the_coordinator_heads_leads_members_and_subagents_and_system_rows_stay_out() {
    let tree = build(&channel(), None);
    let ids: Vec<&str> = tree.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["co", "le", "r1", "s1", "r2", "r3", "s2"]);
    assert_eq!(tree.roots, [0]);
    let shape = |id: &str| {
        let n = node(&tree, id);
        let parent = n.parent.map(|p| id_of(&tree, p).to_string());
        (n.role, n.level, parent)
    };
    let co = Some("co".to_string());
    let le = Some("le".to_string());
    assert_eq!(shape("co"), (Role::Coordinator, 0, None));
    assert_eq!(shape("le"), (Role::Lead, 1, co.clone()));
    assert_eq!(shape("r1"), (Role::Member, 2, le.clone()));
    assert_eq!(shape("s1"), (Role::Subagent, 3, Some("r1".into())));
    assert_eq!(shape("r2"), (Role::Member, 2, le));
    assert_eq!(shape("r3"), (Role::Member, 1, co));
    assert_eq!(shape("s2"), (Role::Subagent, 2, Some("r3".into())));
    let children: Vec<&str> = node(&tree, "le")
        .children
        .iter()
        .map(|&at| id_of(&tree, at))
        .collect();
    assert_eq!(children, ["r1", "r2"]);
    assert_eq!(node(&tree, "s1").who, "subagent");
    assert_eq!(node(&tree, "r1").who, "rust-engineer");
    let archived: Vec<(&str, NodeState)> = (tree.archived.iter())
        .map(|n| (n.id.as_str(), n.state))
        .collect();
    assert_eq!(
        archived,
        [("z1", NodeState::Archived), ("z2", NodeState::Archived)]
    );
}

#[test]
fn without_its_coordinator_each_top_member_is_a_root() {
    let mut channel = channel();
    channel.members.remove(0);
    channel.coordinator_id = "gone".into();
    let tree = build(&channel, None);
    let roots: Vec<&str> = tree.roots.iter().map(|&at| id_of(&tree, at)).collect();
    assert_eq!(roots, ["le", "r3"]);
    assert_eq!(node(&tree, "le").level, 0);
    assert_eq!(node(&tree, "r1").level, 1);
}

#[test]
fn stage_comes_from_the_factory_else_plan_mode_and_progress_from_the_todos_first() {
    let mut channel = channel();
    channel.members[4].plan_mode = true;
    channel.members[5].factory = Some(MemberFactoryView {
        step: None,
        stage: FactoryStage::Shipping,
        progress: Some((5, 5)),
    });
    let tree = build(&channel, None);
    let r1 = node(&tree, "r1");
    assert_eq!(r1.stage, Some(FactoryStage::Building));
    assert_eq!(
        r1.progress,
        Some((3, 4)),
        "its live todos over the hub's copy"
    );
    assert_eq!(r1.task.as_deref(), Some("Footer"));
    assert_eq!(r1.queued, 1);
    assert_eq!(node(&tree, "r2").stage, Some(FactoryStage::Planning));
    let r3 = node(&tree, "r3");
    assert_eq!(r3.stage, Some(FactoryStage::Shipping));
    assert_eq!(r3.progress, Some((5, 5)), "the hub's, without todos");
    assert_eq!(node(&tree, "co").stage, None);
    assert_eq!(node(&tree, "co").progress, None);
}

/// What a case changes on a member.
type Set = fn(&mut AgentSummary);

/// A member with what `set` changes.
fn with(set: Set) -> AgentSummary {
    let mut member = agent("m", 0, None);
    set(&mut member);
    member
}

#[test]
fn each_state_is_the_first_rule_that_holds() {
    let cases: [(Set, bool, NodeState); 9] = [
        (|m| m.error = Some("boom".into()), true, NodeState::Failed),
        (|m| m.held_on_plan_limit = true, true, NodeState::Held),
        (|m| m.waiting_for_sign_in = true, false, NodeState::Held),
        (|m| m.starting = true, false, NodeState::Starting),
        (|m| m.waiting = true, true, NodeState::Waiting),
        (|m| m.reconnecting = true, false, NodeState::Waiting),
        (|_| {}, true, NodeState::Working),
        (
            |m| m.task = Some(task("Done it", true)),
            false,
            NodeState::Done,
        ),
        (|_| {}, false, NodeState::Idle),
    ];
    for (set, working, want) in cases {
        let member = with(set);
        let done = shown_title(&member).is_some_and(|(_, done)| done);
        assert_eq!(state_of(&member, working, done), want, "{member:?}");
    }
}

#[test]
fn a_done_member_is_finished_unless_something_under_it_still_works() {
    let tree = build(&channel(), None);
    assert!(node(&tree, "r2").finished);
    assert!(!node(&tree, "r1").finished, "working");
    assert!(!node(&tree, "le").finished, "not done");

    let mut channel = channel();
    channel.members[1].task = Some(task("Website", true));
    channel.members[4].task = None;
    let tree = build(&channel, None);
    assert_eq!(node(&tree, "le").state, NodeState::Done);
    assert!(!node(&tree, "le").finished, "its member r1 still works");
    channel.members[2].running = false;
    let tree = build(&channel, None);
    assert!(node(&tree, "le").finished, "nothing under it works");
}

#[test]
fn each_member_shows_its_own_merge() {
    let queue = MergeQueueView {
        entries: vec![
            entry("q1", "r1", MergeStateView::Running),
            entry("q2", "r2", MergeStateView::Merged),
            entry("q3", "mystery", MergeStateView::Failed),
        ],
        ..MergeQueueView::default()
    };
    let tree = build(&channel(), Some(&queue));
    assert!(matches!(
        node(&tree, "r1").merge,
        Some(MergeBadge::Testing { .. })
    ));
    assert_eq!(node(&tree, "r2").merge, Some(MergeBadge::Landed));
    assert_eq!(node(&tree, "r3").merge, None);
}

#[test]
fn a_plan_with_a_share_of_its_step_is_counted_by_its_steps() {
    let mut channel = channel();
    let share = StepShare {
        step: 3,
        percent: 40,
    };
    channel.members[2].factory = Some(MemberFactoryView {
        step: Some(share),
        stage: FactoryStage::Building,
        progress: Some((2, 5)),
    });
    let tree = build(&channel, None);
    let r1 = node(&tree, "r1");
    assert_eq!(r1.progress, Some((2, 5)), "the plan's, with its share");
    assert_eq!(r1.step, Some(share));
    let r3 = node(&tree, "r3");
    assert_eq!(r3.step, None, "no share");
}
