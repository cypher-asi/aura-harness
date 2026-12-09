//! GitHub's "Squash and merge" on the fake forge: a PR merged outside the
//! queue, with a commit of its own.

#![allow(clippy::unwrap_used)]

use super::super::git;
use super::FakeForge;
use aura_exec_merge_queue::forge::PrState;
use std::process::Command;

impl FakeForge {
    /// GitHub's "Squash and merge" of PR `number`: one new commit on its
    /// base with the branch's tree, the branch kept. Returns that commit.
    pub fn squash_merge(&self, number: u64) -> String {
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().find(|pr| pr.number == number).unwrap();
        let head = self.tip(&pr.branch).unwrap();
        let tip = self.tip(&pr.target).unwrap();
        let out = Command::new("git")
            .args(["merge-tree", "--write-tree", &tip, &head])
            .current_dir(&self.origin)
            .output()
            .unwrap();
        assert!(out.status.success(), "the squash conflicts");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let tree = stdout.lines().next().unwrap().to_string();
        let message = format!("Squashed #{number}");
        let commit = git(
            &self.origin,
            &["commit-tree", &tree, "-p", &tip, "-m", &message],
        );
        let branch = format!("refs/heads/{}", pr.target);
        git(&self.origin, &["update-ref", &branch, &commit, &tip]);
        pr.head = head;
        pr.state = PrState::Merged;
        pr.merge_commit = Some(commit.clone());
        commit
    }
}
