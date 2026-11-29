//! Which project of the mono-repo a changelog belongs to.
//!
//! The repo holds three projects (`docs/monorepo.md`), each with its own
//! changelog and fragment folder: the harness at the top
//! (`changelog.d/`, `CHANGELOG.md`), the gateway in `gateway/`
//! (`gateway/changelog.d/`, `gateway/CHANGELOG.md`) and the Postgres data
//! layer in `aura-db/` (`aura-db/changelog.d/`, `aura-db/CHANGELOG.md`). A change files its
//! entry with the project whose files it changes, and a change to both
//! writes one fragment in each. Every check that reads fragments runs
//! once per project, against that project's own changelog.

use std::path::Path;

use super::{is_fragment_name, README};

/// A project of the repo and where its changelog lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Project {
    /// How `aura changelog --project` names it
    pub name: &'static str,
    /// The folder its fragments live in, relative to the repo's top
    pub fragment_dir: &'static str,
    /// Its changelog, relative to the repo's top
    pub changelog: &'static str,
    /// The folder its files are in, relative to the repo's top; empty for
    /// the harness, which is everything not in another project's folder
    pub root: &'static str,
}

impl Project {
    /// The harness: everything outside `gateway/`.
    pub const HARNESS: Self = Self {
        name: "harness",
        fragment_dir: "changelog.d",
        changelog: "CHANGELOG.md",
        root: "",
    };

    /// The gateway, in `gateway/`.
    pub const GATEWAY: Self = Self {
        name: "gateway",
        fragment_dir: "gateway/changelog.d",
        changelog: "gateway/CHANGELOG.md",
        root: "gateway",
    };

    /// The Postgres data layer, in `aura-db/`.
    pub const DB: Self = Self {
        name: "aura-db",
        fragment_dir: "aura-db/changelog.d",
        changelog: "aura-db/CHANGELOG.md",
        root: "aura-db",
    };

    /// The project called `name`, as `aura changelog --project` takes it.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        PROJECTS.into_iter().find(|project| project.name == name)
    }

    /// The project `path`, relative to the repo's top, belongs to.
    #[must_use]
    pub fn of_path(path: &str) -> Self {
        let path = Path::new(path);
        PROJECTS
            .into_iter()
            .find(|project| !project.root.is_empty() && path.starts_with(project.root))
            .unwrap_or(Self::HARNESS)
    }

    /// Whether `path`, relative to the repo's top, is one of this
    /// project's fragments: a `.md` file in its folder other than the
    /// [`README`].
    #[must_use]
    pub fn is_fragment_path(self, path: &str) -> bool {
        let path = Path::new(path);
        path.parent() == Some(Path::new(self.fragment_dir)) && is_fragment_name(path)
    }

    /// The fragment `fragment_name` of this project, relative to the
    /// repo's top: `gateway/changelog.d/fix-x-rus1.md`.
    #[must_use]
    pub fn fragment_path(self, fragment_name: &str) -> String {
        format!("{}/{fragment_name}", self.fragment_dir)
    }

    /// What the README of the project's folder is, relative to the top.
    #[must_use]
    pub fn readme(self) -> String {
        self.fragment_path(README)
    }
}

/// Every project of the repo, the harness first.
pub const PROJECTS: [Project; 3] = [Project::HARNESS, Project::GATEWAY, Project::DB];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_belongs_to_the_gateway_only_under_its_folder() {
        for (path, project) in [
            ("gateway/crates/core/src/lib.rs", Project::GATEWAY),
            ("gateway/CHANGELOG.md", Project::GATEWAY),
            ("crates/exec/x.rs", Project::HARNESS),
            ("gateway-notes.md", Project::HARNESS),
            ("docs/gateway/x.md", Project::HARNESS),
            ("CHANGELOG.md", Project::HARNESS),
            ("aura-db/crates/aura-db/src/lib.rs", Project::DB),
            ("aura-dbx/x.rs", Project::HARNESS),
        ] {
            assert_eq!(Project::of_path(path), project, "{path}");
        }
    }

    #[test]
    fn each_project_knows_only_its_own_fragments() {
        let (harness, gateway) = (Project::HARNESS, Project::GATEWAY);
        assert!(harness.is_fragment_path("changelog.d/fix.md"));
        assert!(!harness.is_fragment_path("gateway/changelog.d/fix.md"));
        assert!(gateway.is_fragment_path("gateway/changelog.d/fix.md"));
        assert!(!gateway.is_fragment_path("changelog.d/fix.md"));
        assert!(!gateway.is_fragment_path("gateway/changelog.d/README.md"));
        assert!(!gateway.is_fragment_path("gateway/changelog.d/notes.txt"));
        assert_eq!(gateway.fragment_path("x.md"), "gateway/changelog.d/x.md");
        assert_eq!(Project::named("gateway"), Some(gateway));
        assert_eq!(Project::named("router"), None);
        assert_eq!(Project::named("aura-db"), Some(Project::DB));
        assert!(Project::DB.is_fragment_path("aura-db/changelog.d/x.md"));
        assert!(!harness.is_fragment_path("aura-db/changelog.d/x.md"));
    }
}
