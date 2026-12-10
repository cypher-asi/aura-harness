//! Where an agent's work is: its repo and branch, and the folder it works
//! in, as one reusable block any front end draws the same way.
//!
//! The app fills a [`WorkspaceView`] for an agent from what it knows (the
//! agent's folder, the branch checked out there, the repo's `origin`);
//! [`WorkspaceBlock::new`] turns it into rows a front end draws, each an
//! icon, a text and an optional muted note under it:
//!
//! ```text
//! ⎇  cypher-asi/aura-harness
//!    aura/fix-login-rus431
//! 🗀  ~/code/aura-harness
//!    Local
//! ```
//!
//! The terminal draws it with `aura_ui_widgets::components::
//! workspace_block_lines`; the desktop shows those cells with the icons
//! drawn as Carbon outlines. A card of several agents shows the place
//! they share once and each agent's branch under its own heading
//! ([`crate::workspace_group`]).

use crate::host::PlacementView;
use crate::icon::Icon;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the app knows of where an agent works.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceView {
    /// The repo, as `owner/name` for one on GitHub, else its folder's name
    #[serde(default)]
    pub repo: Option<String>,
    /// The branch checked out; none when `HEAD` is detached or unknown
    #[serde(default)]
    pub branch: Option<String>,
    /// The folder it works in, in full
    #[serde(default)]
    pub folder: Option<String>,
}

/// One row of a [`WorkspaceBlock`]: an icon, its text, and a muted note
/// on the line under it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceRow {
    pub icon: Icon,
    pub text: String,
    pub note: Option<String>,
}

/// The repo/branch and folder rows of an agent, in the order drawn.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceBlock {
    pub rows: Vec<WorkspaceRow>,
}

/// What a folder row says when the agent has no folder.
pub const NO_FOLDER: &str = "No folder";

impl WorkspaceBlock {
    /// The block of `view` for an agent running at `placement`, its
    /// folder with `home` shortened to `~`. The repo row is the repo with
    /// the branch under it; with no repo the branch takes its place, and
    /// with neither there is no repo row. The folder row always shows,
    /// with where the agent runs under it.
    #[must_use]
    pub fn new(view: &WorkspaceView, placement: PlacementView, home: Option<&Path>) -> Self {
        let mut rows = Vec::with_capacity(2);
        let repo = non_empty(view.repo.as_deref());
        let branch = non_empty(view.branch.as_deref());
        match (repo, branch) {
            (Some(repo), branch) => rows.push(WorkspaceRow {
                icon: Icon::Branch,
                text: repo.to_owned(),
                note: branch.map(str::to_owned),
            }),
            (None, Some(branch)) => rows.push(WorkspaceRow {
                icon: Icon::Branch,
                text: branch.to_owned(),
                note: None,
            }),
            (None, None) => {}
        }
        let folder = non_empty(view.folder.as_deref())
            .map_or_else(|| NO_FOLDER.to_owned(), |folder| tilde(folder, home));
        rows.push(WorkspaceRow {
            icon: Icon::Folder,
            text: folder,
            note: Some(placement_title(placement).to_owned()),
        });
        Self { rows }
    }
}

/// `Local` or `Cloud`: where an agent runs, as a card says it.
#[must_use]
pub const fn placement_title(placement: PlacementView) -> &'static str {
    match placement {
        PlacementView::Local => "Local",
        PlacementView::Cloud => "Cloud",
    }
}

/// `folder` with `home` at its start shown as `~` (`~/code/aura`), and
/// `~` for `home` itself; any other folder as it is.
#[must_use]
pub fn tilde(folder: &str, home: Option<&Path>) -> String {
    let Some(home) = home.filter(|home| !home.as_os_str().is_empty()) else {
        return folder.to_owned();
    };
    match Path::new(folder).strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.to_owned(),
    }
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(repo: Option<&str>, branch: Option<&str>, folder: Option<&str>) -> WorkspaceView {
        WorkspaceView {
            repo: repo.map(Into::into),
            branch: branch.map(Into::into),
            folder: folder.map(Into::into),
        }
    }

    #[test]
    fn home_is_shown_as_a_tilde() {
        let home = Some(Path::new("/home/n3o"));
        let cases = [
            ("/home/n3o/code/aura-harness", "~/code/aura-harness"),
            ("/home/n3o", "~"),
            ("/home/n3other/x", "/home/n3other/x"),
            ("/srv/aura", "/srv/aura"),
        ];
        for (folder, shown) in cases {
            assert_eq!(tilde(folder, home), shown, "{folder}");
        }
        assert_eq!(tilde("/home/n3o/x", None), "/home/n3o/x");
    }

    #[test]
    fn a_full_view_is_the_repo_over_its_branch_then_the_folder_over_where_it_runs() {
        let full = view(
            Some("cypher-asi/aura-harness"),
            Some("aura/x-rus1"),
            Some("/home/n3o/code/aura-harness"),
        );
        let block = WorkspaceBlock::new(&full, PlacementView::Local, Some(Path::new("/home/n3o")));
        assert_eq!(
            block.rows,
            vec![
                WorkspaceRow {
                    icon: Icon::Branch,
                    text: "cypher-asi/aura-harness".into(),
                    note: Some("aura/x-rus1".into()),
                },
                WorkspaceRow {
                    icon: Icon::Folder,
                    text: "~/code/aura-harness".into(),
                    note: Some("Local".into()),
                },
            ]
        );
    }

    #[test]
    fn missing_parts_give_way() {
        let branch_only =
            WorkspaceBlock::new(&view(None, Some("main"), None), PlacementView::Cloud, None);
        assert_eq!(branch_only.rows[0].text, "main");
        assert_eq!(branch_only.rows[0].note, None);
        assert_eq!(branch_only.rows[1].text, NO_FOLDER);
        assert_eq!(branch_only.rows[1].note.as_deref(), Some("Cloud"));

        let nothing = WorkspaceBlock::new(&view(Some(" "), None, None), PlacementView::Local, None);
        assert_eq!(nothing.rows.len(), 1, "only the folder row");
        assert_eq!(nothing.rows[0].icon, Icon::Folder);
    }

    #[test]
    fn a_view_round_trips_and_reads_when_fields_are_missing() {
        let full = view(Some("o/r"), Some("b"), Some("/f"));
        let json = serde_json::to_string(&full).unwrap();
        assert_eq!(serde_json::from_str::<WorkspaceView>(&json).unwrap(), full);
        let empty: WorkspaceView = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, WorkspaceView::default());
    }
}
