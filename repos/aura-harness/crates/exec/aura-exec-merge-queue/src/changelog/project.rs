//! Which project of the mono-repo a changelog belongs to.
//!
//! The repo holds six projects under `repos/` (`docs/monorepo.md`), each
//! with its own changelog and fragment folder: the harness in
//! `repos/aura-harness`, the gateway in `repos/aura-gateway`, the
//! Postgres data layer in `repos/aura-db`, the UI component framework
//! in `repos/zui`, the billing service in `repos/z-billing` and the
//! backend Aura API in `repos/aura-api`, each with a `changelog.d/` and a `CHANGELOG.md` of its
//! own. A file outside `repos/` (the company docs,
//! `.github/`, `.aura/`) counts as the harness's. A change files its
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
    /// The folder its files are in, relative to the repo's top
    pub root: &'static str,
}

impl Project {
    /// The harness, in `repos/aura-harness`, and everything outside
    /// `repos/`.
    pub const HARNESS: Self = Self {
        name: "harness",
        fragment_dir: "repos/aura-harness/changelog.d",
        changelog: "repos/aura-harness/CHANGELOG.md",
        root: "repos/aura-harness",
    };

    /// The gateway, in `repos/aura-gateway`.
    pub const GATEWAY: Self = Self {
        name: "gateway",
        fragment_dir: "repos/aura-gateway/changelog.d",
        changelog: "repos/aura-gateway/CHANGELOG.md",
        root: "repos/aura-gateway",
    };

    /// The Postgres data layer, in `repos/aura-db`.
    pub const DB: Self = Self {
        name: "aura-db",
        fragment_dir: "repos/aura-db/changelog.d",
        changelog: "repos/aura-db/CHANGELOG.md",
        root: "repos/aura-db",
    };

    /// The UI component framework, in `repos/zui`.
    pub const ZUI: Self = Self {
        name: "zui",
        fragment_dir: "repos/zui/changelog.d",
        changelog: "repos/zui/CHANGELOG.md",
        root: "repos/zui",
    };

    /// The billing service, in `repos/z-billing`.
    pub const BILLING: Self = Self {
        name: "z-billing",
        fragment_dir: "repos/z-billing/changelog.d",
        changelog: "repos/z-billing/CHANGELOG.md",
        root: "repos/z-billing",
    };

    /// The backend Aura API, in `repos/aura-api`.
    pub const API: Self = Self {
        name: "aura-api",
        fragment_dir: "repos/aura-api/changelog.d",
        changelog: "repos/aura-api/CHANGELOG.md",
        root: "repos/aura-api",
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
            .find(|project| path.starts_with(project.root))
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
pub const PROJECTS: [Project; 6] = [
    Project::HARNESS,
    Project::GATEWAY,
    Project::DB,
    Project::ZUI,
    Project::BILLING,
    Project::API,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_belongs_to_the_gateway_only_under_its_folder() {
        for (path, project) in [
            (
                "repos/aura-gateway/crates/core/src/lib.rs",
                Project::GATEWAY,
            ),
            ("repos/aura-gateway/CHANGELOG.md", Project::GATEWAY),
            ("repos/aura-harness/crates/exec/x.rs", Project::HARNESS),
            ("docs/monorepo.md", Project::HARNESS),
            (".github/CODEOWNERS", Project::HARNESS),
            ("repos/aura-gatewayx/y.rs", Project::HARNESS),
            ("repos/aura-db/crates/aura-db/src/lib.rs", Project::DB),
            ("aura-db/x.rs", Project::HARNESS),
            ("repos/zui/crates/zui/src/lib.rs", Project::ZUI),
            ("repos/zuix/a.rs", Project::HARNESS),
            (
                "repos/z-billing/crates/z-billing-core/src/lib.rs",
                Project::BILLING,
            ),
            ("repos/z-billingx/a.rs", Project::HARNESS),
            ("repos/aura-api/crates/aura-api/src/main.rs", Project::API),
            ("repos/aura-apix/a.rs", Project::HARNESS),
        ] {
            assert_eq!(Project::of_path(path), project, "{path}");
        }
    }

    #[test]
    fn each_project_knows_only_its_own_fragments() {
        let (harness, gateway) = (Project::HARNESS, Project::GATEWAY);
        assert!(harness.is_fragment_path("repos/aura-harness/changelog.d/fix.md"));
        assert!(!harness.is_fragment_path("repos/aura-gateway/changelog.d/fix.md"));
        assert!(gateway.is_fragment_path("repos/aura-gateway/changelog.d/fix.md"));
        assert!(!gateway.is_fragment_path("repos/aura-harness/changelog.d/fix.md"));
        assert!(!gateway.is_fragment_path("repos/aura-gateway/changelog.d/README.md"));
        assert!(!gateway.is_fragment_path("repos/aura-gateway/changelog.d/notes.txt"));
        assert_eq!(
            gateway.fragment_path("x.md"),
            "repos/aura-gateway/changelog.d/x.md"
        );
        assert_eq!(Project::named("gateway"), Some(gateway));
        assert_eq!(Project::named("router"), None);
        assert_eq!(Project::named("aura-db"), Some(Project::DB));
        assert!(Project::DB.is_fragment_path("repos/aura-db/changelog.d/x.md"));
        assert!(!harness.is_fragment_path("repos/aura-db/changelog.d/x.md"));
        assert_eq!(Project::named("zui"), Some(Project::ZUI));
        assert!(Project::ZUI.is_fragment_path("repos/zui/changelog.d/x.md"));
        assert!(!harness.is_fragment_path("repos/zui/changelog.d/x.md"));
        assert_eq!(Project::named("z-billing"), Some(Project::BILLING));
        assert!(Project::BILLING.is_fragment_path("repos/z-billing/changelog.d/x.md"));
        assert!(!harness.is_fragment_path("repos/z-billing/changelog.d/x.md"));
        assert_eq!(Project::named("aura-api"), Some(Project::API));
        assert!(Project::API.is_fragment_path("repos/aura-api/changelog.d/x.md"));
        assert!(!harness.is_fragment_path("repos/aura-api/changelog.d/x.md"));
        assert!(!Project::DB.is_fragment_path("repos/aura-api/changelog.d/x.md"));
    }
}
