//! Sweeping member branches in the user's clone: which go, which stay.

use super::{git, world, write};
use crate::local_git::sweep;
use std::collections::HashSet;

fn branches(world: &super::World) -> Vec<String> {
    let listed = git(
        &world.clone,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
    );
    listed.lines().map(str::to_string).collect()
}

/// A branch `name` in the clone off `main`, with a commit of its own
/// writing `file` when given.
fn branch(world: &super::World, name: &str, file: Option<&str>) -> String {
    git(&world.clone, &["branch", name, "main"]);
    if let Some(file) = file {
        git(&world.clone, &["switch", "-q", name]);
        write(&world.clone, file, "work\n");
        git(&world.clone, &["add", "-A"]);
        git(&world.clone, &["commit", "-qm", &format!("work on {name}")]);
        git(&world.clone, &["switch", "-q", "main"]);
    }
    git(&world.clone, &["rev-parse", name])
}

#[tokio::test]
async fn member_branches_another_ref_holds_go_and_are_named_with_their_tips() {
    let world = world();
    let main = world.tip("main");
    branch(&world, "aura/agent-0214ba1b", None);
    branch(&world, "aura/reviewer-005f3098", None);
    let swept = sweep(&world.clone, &HashSet::new()).await.unwrap();
    let mut deleted = swept.deleted.clone();
    deleted.sort();
    assert_eq!(
        deleted,
        [
            ("aura/agent-0214ba1b".to_string(), main.clone()),
            ("aura/reviewer-005f3098".to_string(), main),
        ]
    );
    assert_eq!(branches(&world), ["main"]);
}

#[tokio::test]
async fn a_member_branch_with_work_of_its_own_stays() {
    let world = world();
    branch(&world, "aura/agent-0214ba1b", Some("mine.txt"));
    let swept = sweep(&world.clone, &HashSet::new()).await.unwrap();
    assert!(swept.deleted.is_empty());
    assert_eq!(swept.holding_work, ["aura/agent-0214ba1b"]);
    assert!(branches(&world).contains(&"aura/agent-0214ba1b".to_string()));
}

#[tokio::test]
async fn a_commit_only_member_branches_hold_keeps_all_of_them() {
    let world = world();
    let tip = branch(&world, "aura/agent-0214ba1b", Some("mine.txt"));
    git(&world.clone, &["branch", "aura/reviewer-005f3098", &tip]);
    let swept = sweep(&world.clone, &HashSet::new()).await.unwrap();
    assert!(swept.deleted.is_empty(), "{swept:?}");
    assert_eq!(branches(&world).len(), 3);
}

#[tokio::test]
async fn kept_checked_out_pushed_and_task_branches_stay() {
    let world = world();
    branch(&world, "aura/agent-0000000a", None);
    branch(&world, "aura/agent-0000000b", None);
    branch(&world, "aura/fix-login-rus220", None);
    let tree = world.clone.with_file_name("member-tree");
    git(
        &world.clone,
        &[
            "worktree",
            "add",
            "-q",
            tree.to_str().unwrap(),
            "aura/agent-0000000b",
        ],
    );
    world.push_branch("aura/agent-0000000c", "c.txt");
    git(&world.clone, &["fetch", "-q", "origin"]);
    git(
        &world.clone,
        &[
            "branch",
            "aura/agent-0000000c",
            "origin/aura/agent-0000000c",
        ],
    );
    let keep = HashSet::from(["aura/agent-0000000a".to_string()]);
    let swept = sweep(&world.clone, &keep).await.unwrap();
    assert!(swept.deleted.is_empty(), "{swept:?}");
    assert_eq!(branches(&world).len(), 5);
}

#[tokio::test]
async fn a_worktree_whose_folder_went_no_longer_holds_its_branch() {
    let world = world();
    branch(&world, "aura/agent-0000000d", None);
    let tree = world.clone.with_file_name("gone-tree");
    git(
        &world.clone,
        &[
            "worktree",
            "add",
            "-q",
            tree.to_str().unwrap(),
            "aura/agent-0000000d",
        ],
    );
    std::fs::remove_dir_all(&tree).unwrap();
    let swept = sweep(&world.clone, &HashSet::new()).await.unwrap();
    assert_eq!(swept.deleted.len(), 1, "{swept:?}");
    assert_eq!(branches(&world), ["main"]);
}
