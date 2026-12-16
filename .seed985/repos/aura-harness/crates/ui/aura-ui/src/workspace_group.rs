//! Agents grouped by where they work, branch aside: the repo, the folder
//! and whether they run here or in the cloud. A card of several agents
//! shows each place once, then the agents working there, each with its
//! own branch, instead of repeating the place for every agent.
//!
//! ```text
//! ⎇  cypher-asi/aura-harness
//! 🗀  ~/code/aura-harness
//!    Cloud
//! 2 agents
//!
//! RUS441 Channel overlay grouping
//! ⎇  aura/channel-overlay-rus441
//! RUS442 Fix menu shift
//! ⎇  aura/menu-shift-rus442
//! ```

use crate::host::PlacementView;
use crate::workspace::{WorkspaceBlock, WorkspaceView};
use std::path::Path;

/// Where an agent works, branch aside: what agents sharing a group share.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspacePlace {
    /// The repo, trimmed; none when unknown or blank
    pub repo: Option<String>,
    /// The folder in full, trimmed; none when unknown or blank
    pub folder: Option<String>,
    /// Where the agent runs
    pub placement: PlacementView,
}

impl WorkspacePlace {
    /// The place of an agent whose workspace is `view`, running at
    /// `placement`. Blank values count as unknown, so they group with
    /// missing ones.
    #[must_use]
    pub fn of(view: &WorkspaceView, placement: PlacementView) -> Self {
        Self {
            repo: non_empty(view.repo.as_deref()).map(str::to_owned),
            folder: non_empty(view.folder.as_deref()).map(str::to_owned),
            placement,
        }
    }

    /// The rows a group's head shows: the repo with no branch under it,
    /// then the folder (with `home` as `~`) over where its agents run.
    #[must_use]
    pub fn block(&self, home: Option<&Path>) -> WorkspaceBlock {
        let view = WorkspaceView {
            repo: self.repo.clone(),
            branch: None,
            folder: self.folder.clone(),
        };
        WorkspaceBlock::new(&view, self.placement, home)
    }
}

/// The branch of `view`, trimmed; none when it is unknown or blank.
#[must_use]
pub fn branch_of(view: &WorkspaceView) -> Option<&str> {
    non_empty(view.branch.as_deref())
}

/// `items` grouped by their place: one group per distinct place, in the
/// order each place first appears, its items in the order given.
#[must_use]
pub fn group_by_place<T>(
    items: impl IntoIterator<Item = (WorkspacePlace, T)>,
) -> Vec<(WorkspacePlace, Vec<T>)> {
    let mut groups: Vec<(WorkspacePlace, Vec<T>)> = Vec::new();
    for (place, item) in items {
        match groups.iter_mut().find(|(seen, _)| *seen == place) {
            Some((_, members)) => members.push(item),
            None => groups.push((place, vec![item])),
        }
    }
    groups
}

/// `1 agent` or `N agents`: how many work in a group.
#[must_use]
pub fn agents_label(count: usize) -> String {
    if count == 1 {
        "1 agent".to_owned()
    } else {
        format!("{count} agents")
    }
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon::Icon;
    use crate::workspace::NO_FOLDER;

    fn view(repo: Option<&str>, branch: Option<&str>, folder: Option<&str>) -> WorkspaceView {
        WorkspaceView {
            repo: repo.map(Into::into),
            branch: branch.map(Into::into),
            folder: folder.map(Into::into),
        }
    }

    fn harness(branch: &str) -> WorkspaceView {
        view(
            Some("cypher-asi/aura-harness"),
            Some(branch),
            Some("/home/n3o/code/aura-harness"),
        )
    }

    #[test]
    fn agents_on_one_place_with_different_branches_form_one_group() {
        let items = ["a", "b", "c"].map(|id| {
            let place = WorkspacePlace::of(&harness(&format!("aura/{id}")), PlacementView::Cloud);
            (place, id)
        });
        let groups = group_by_place(items);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, ["a", "b", "c"]);
        assert_eq!(groups[0].0.repo.as_deref(), Some("cypher-asi/aura-harness"));
    }

    #[test]
    fn a_different_folder_repo_or_placement_starts_a_group_in_first_seen_order() {
        let other_folder = view(Some("cypher-asi/aura-harness"), None, Some("/srv/aura"));
        let other_repo = view(
            Some("cypher-asi/zode"),
            None,
            Some("/home/n3o/code/aura-harness"),
        );
        let items = [
            (
                WorkspacePlace::of(&harness("x"), PlacementView::Local),
                "local",
            ),
            (
                WorkspacePlace::of(&harness("y"), PlacementView::Cloud),
                "cloud",
            ),
            (
                WorkspacePlace::of(&other_folder, PlacementView::Local),
                "folder",
            ),
            (
                WorkspacePlace::of(&harness("z"), PlacementView::Local),
                "local2",
            ),
            (
                WorkspacePlace::of(&other_repo, PlacementView::Local),
                "repo",
            ),
        ];
        let groups: Vec<Vec<&str>> = group_by_place(items)
            .into_iter()
            .map(|(_, members)| members)
            .collect();
        assert_eq!(
            groups,
            vec![
                vec!["local", "local2"],
                vec!["cloud"],
                vec!["folder"],
                vec!["repo"]
            ]
        );
    }

    #[test]
    fn blank_values_group_with_missing_ones() {
        let blank = WorkspacePlace::of(&view(Some(" "), None, Some("")), PlacementView::Local);
        let missing = WorkspacePlace::of(&WorkspaceView::default(), PlacementView::Local);
        assert_eq!(blank, missing);
    }

    #[test]
    fn a_head_is_the_repo_without_a_branch_then_the_folder_over_where_it_runs() {
        let place = WorkspacePlace::of(&harness("aura/x"), PlacementView::Cloud);
        let block = place.block(Some(Path::new("/home/n3o")));
        assert_eq!(block.rows.len(), 2);
        assert_eq!(block.rows[0].icon, Icon::Branch);
        assert_eq!(block.rows[0].text, "cypher-asi/aura-harness");
        assert_eq!(block.rows[0].note, None, "no branch in the head");
        assert_eq!(block.rows[1].text, "~/code/aura-harness");
        assert_eq!(block.rows[1].note.as_deref(), Some("Cloud"));

        let nowhere = WorkspacePlace::of(&WorkspaceView::default(), PlacementView::Local);
        let block = nowhere.block(None);
        assert_eq!(block.rows.len(), 1, "only the folder row");
        assert_eq!(block.rows[0].text, NO_FOLDER);
    }

    #[test]
    fn a_branch_is_trimmed_and_blank_is_none() {
        assert_eq!(branch_of(&harness(" aura/x ")), Some("aura/x"));
        assert_eq!(branch_of(&harness("  ")), None);
        assert_eq!(branch_of(&WorkspaceView::default()), None);
    }

    #[test]
    fn the_count_reads_one_agent_or_n_agents() {
        assert_eq!(agents_label(1), "1 agent");
        assert_eq!(agents_label(3), "3 agents");
        assert_eq!(agents_label(0), "0 agents");
    }
}
