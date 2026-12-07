//! A folder inside a project's git checkout is that project, not a new one.

use super::*;

/// A git checkout in a new folder `name` under `parent`, with
/// `repos/inner` in it.
fn checkout(parent: &Path, name: &str) -> std::path::PathBuf {
    let top = parent.join(name);
    fs::create_dir_all(top.join(".git")).unwrap();
    fs::create_dir_all(top.join("repos/inner")).unwrap();
    top
}

#[test]
fn a_subfolder_of_a_projects_checkout_opens_that_project() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let top = checkout(parent.path(), "site");
    let mut registry = open(dir.path(), launch.path());
    let (first, opened) = registry.open_project(&top).unwrap();
    assert_eq!(opened, Opened::Created);
    let projects = registry.projects().len();

    let (found, opened) = registry.open_project(&top.join("repos/inner")).unwrap();
    assert_eq!(opened, Opened::Existing);
    assert_eq!(found, first);
    assert_eq!(registry.projects().len(), projects);
}

#[test]
fn a_removed_project_comes_back_for_a_subfolder_of_its_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let top = checkout(parent.path(), "site");
    let mut registry = open(dir.path(), launch.path());
    let (first, _) = registry.open_project(&top).unwrap();
    let project = registry.project_of(first.agent_id()).unwrap().id.clone();
    registry.remove_project(&project).unwrap();
    let projects = registry.projects().len();

    let (agent, opened) = registry.open_project(&top.join("repos")).unwrap();
    assert_eq!(opened, Opened::Revived);
    assert_eq!(agent.project_id.as_deref(), Some(project.as_str()));
    assert_eq!(registry.projects().len(), projects);
}

#[test]
fn a_folder_outside_the_projects_checkout_is_a_project_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let plain = parent.path().join("plain");
    fs::create_dir_all(plain.join("sub")).unwrap();
    let outer = checkout(parent.path(), "outer");
    let nested = outer.join("repos/inner");
    fs::create_dir(nested.join(".git")).unwrap();
    let mut registry = open(dir.path(), launch.path());
    registry.open_project(&plain).unwrap();
    registry.open_project(&outer).unwrap();

    // Not in git: only the folder itself is the project.
    let (_, opened) = registry.open_project(&plain.join("sub")).unwrap();
    assert_eq!(opened, Opened::Created);
    // A repo of its own inside the project's checkout.
    let (_, opened) = registry.open_project(&nested).unwrap();
    assert_eq!(opened, Opened::Created);
    // A folder holding a project is no part of it.
    let (_, opened) = registry.open_project(parent.path()).unwrap();
    assert_eq!(opened, Opened::Created);
}
