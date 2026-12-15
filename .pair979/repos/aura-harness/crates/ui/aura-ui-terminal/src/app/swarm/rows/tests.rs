use super::*;
use crate::app::swarm::tree::tests::channel;
use crate::app::swarm::tree::{AgentLive, TreeSources};
use crate::events::AgentSummary;

fn tree() -> SwarmTree {
    let live = |member: &AgentSummary| AgentLive {
        working: member.running,
        ..AgentLive::default()
    };
    SwarmTree::build(&TreeSources {
        channel: &channel(),
        queue: None,
        now: 0,
        agent_of: &|_| None,
        live: &live,
    })
}

/// Each row as text: a node by its id.
fn names(tree: &SwarmTree, rows: &[SwarmRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            SwarmRow::Channel => "#".to_string(),
            SwarmRow::Node(at) => tree.nodes[*at].id.clone(),
            SwarmRow::Finished { count, .. } => format!("{count} finished"),
            SwarmRow::ArchivedHeading { count } => format!("archived {count}"),
            SwarmRow::Archived(at) => tree.archived[*at].id.clone(),
        })
        .collect()
}

#[test]
fn finished_and_archived_members_start_folded() {
    let tree = tree();
    let rows = visible_rows(&tree, &SwarmFolds::default());
    assert_eq!(
        names(&tree, &rows),
        [
            "#",
            "co",
            "le",
            "r1",
            "s1",
            "1 finished",
            "r3",
            "s2",
            "archived 2"
        ]
    );
    let spans: Vec<usize> = rows.iter().map(|row| row.span()).collect();
    assert_eq!(spans, [2, 2, 2, 2, 2, 1, 2, 2, 1]);
}

#[test]
fn opening_a_group_shows_its_members_and_folding_a_node_hides_its_subtree() {
    let tree = tree();
    let mut folds = SwarmFolds::default();
    let le = tree.nodes.iter().position(|node| node.id == "le");
    folds
        .finished_open
        .insert(SwarmFolds::finished_key(&tree, le));
    folds.archived_open = true;
    let rows = visible_rows(&tree, &folds);
    assert_eq!(
        names(&tree, &rows),
        [
            "#",
            "co",
            "le",
            "r1",
            "s1",
            "1 finished",
            "r2",
            "r3",
            "s2",
            "archived 2",
            "z1",
            "z2"
        ]
    );

    folds.folded.insert("le".into());
    folds.folded.insert("r3".into());
    let rows = visible_rows(&tree, &folds);
    assert_eq!(
        names(&tree, &rows),
        ["#", "co", "le", "r3", "archived 2", "z1", "z2"]
    );
}
