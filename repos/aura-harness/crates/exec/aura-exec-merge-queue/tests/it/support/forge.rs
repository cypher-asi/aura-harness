//! A forge that acts like GitHub over the test's bare origin: PRs of its
//! branches, comments and statuses kept for the test to read, and a
//! merge that makes a merge commit on `main` only while the PR's head is
//! the one it is given.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use super::git;
use async_trait::async_trait;
use aura_exec_merge_queue::forge::{
    CheckGate, CheckState, Forge, ForgeError, MergeOutcome, OpenPull, PrRequest, PrState,
    PullRequest, RevisionChecks,
};
use aura_exec_merge_queue::PrRef;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// One PR of the fake forge.
#[derive(Debug, Clone)]
pub struct FakePr {
    pub number: u64,
    pub branch: String,
    pub target: String,
    pub title: String,
    pub body: String,
    pub state: PrState,
    pub head: String,
    pub merge_commit: Option<String>,
    pub draft: bool,
    pub fork: bool,
}

mod required;

type Hook = Box<dyn FnOnce() + Send>;

/// GitHub, as far as the queue uses it, over `origin`.
pub struct FakeForge {
    origin: PathBuf,
    pub prs: Mutex<Vec<FakePr>>,
    pub comments: Mutex<Vec<(u64, String)>>,
    pub statuses: Mutex<Vec<(String, CheckState, String)>>,
    /// Successive external CI snapshots, by PR number and exact head.
    checks: Mutex<HashMap<(u64, String), VecDeque<RevisionChecks>>>,
    pub check_reads: Mutex<Vec<(u64, String)>>,
    pub required: required::RequiredChecks,
    /// Every call fails as GitHub being unreachable while set
    pub unavailable: AtomicBool,
    /// Marks a PR merged once its head is on its base, as GitHub does;
    /// on by default
    pub auto_merges: AtomicBool,
    /// Runs once, just before the next merge: someone pushes, or closes
    /// the PR, between the test and the merge
    before_merge: Mutex<Option<Hook>>,
    /// While non-zero, each `pr` read takes one off and shows the PR as
    /// it was last shown, as GitHub does for a few seconds after a push
    pub stale_reads: AtomicUsize,
    /// PRs opened through `open_or_find`
    created: AtomicUsize,
    /// PR creations refused: no commits between the branch and its base
    refused: AtomicUsize,
    /// The branches made the repo's default, in order
    pub default_branches: Mutex<Vec<String>>,
    /// How many times the queue asked for a branch's merged PR
    pub merged_asks: AtomicUsize,
}

impl FakeForge {
    pub fn new(origin: PathBuf) -> Self {
        Self {
            origin,
            prs: Mutex::default(),
            comments: Mutex::default(),
            statuses: Mutex::default(),
            checks: Mutex::default(),
            check_reads: Mutex::default(),
            required: required::RequiredChecks::default(),
            unavailable: AtomicBool::new(false),
            auto_merges: AtomicBool::new(true),
            before_merge: Mutex::default(),
            stale_reads: AtomicUsize::new(0),
            created: AtomicUsize::new(0),
            refused: AtomicUsize::new(0),
            default_branches: Mutex::default(),
            merged_asks: AtomicUsize::new(0),
        }
    }

    /// Advance once per read, then keep returning the last snapshot.
    pub fn script_checks(
        &self,
        number: u64,
        head: &str,
        states: impl IntoIterator<Item = RevisionChecks>,
    ) {
        self.checks
            .lock()
            .unwrap()
            .insert((number, head.to_string()), states.into_iter().collect());
    }

    pub fn before_next_merge(&self, hook: impl FnOnce() + Send + 'static) {
        *self.before_merge.lock().unwrap() = Some(Box::new(hook));
    }

    pub fn close(&self, number: u64) {
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().find(|pr| pr.number == number).unwrap();
        pr.state = PrState::Closed;
    }

    /// A PR opened by hand on GitHub, for `branch`, which was pushed
    /// to origin without the queue hearing of it.
    pub fn open_by_hand(&self, branch: &str, target: &str) -> u64 {
        let mut prs = self.prs.lock().unwrap();
        let number = prs.len() as u64 + 1;
        prs.push(FakePr {
            number,
            branch: branch.to_string(),
            target: target.to_string(),
            title: branch.to_string(),
            body: String::new(),
            state: PrState::Open,
            head: self.tip(branch).unwrap_or_default(),
            merge_commit: None,
            draft: false,
            fork: false,
        });
        number
    }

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

    pub fn pr_of(&self, branch: &str) -> FakePr {
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().rev().find(|pr| pr.branch == branch).unwrap();
        self.view(pr);
        pr.clone()
    }

    pub fn comments_on(&self, number: u64) -> Vec<String> {
        self.comments
            .lock()
            .unwrap()
            .iter()
            .filter(|(on, _)| *on == number)
            .map(|(_, body)| body.clone())
            .collect()
    }

    pub fn status_of(&self, sha: &str) -> Option<CheckState> {
        self.statuses
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(on, _, _)| on == sha)
            .map(|(_, state, _)| *state)
    }

    /// The tip of `branch` on origin; `None` once it is deleted.
    pub fn tip(&self, branch: &str) -> Option<String> {
        let out = Command::new("git")
            .args(["rev-parse", "--verify", "--quiet"])
            .arg(format!("refs/heads/{branch}"))
            .current_dir(&self.origin)
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Whether commit `sha` is on `branch` of origin.
    fn on(&self, sha: &str, branch: &str) -> bool {
        Command::new("git")
            .args(["merge-base", "--is-ancestor", sha])
            .arg(format!("refs/heads/{branch}"))
            .current_dir(&self.origin)
            .status()
            .is_ok_and(|status| status.success())
    }

    /// How many PRs the queue asked to open (`gh pr create`), refused
    /// ones included.
    pub fn create_calls(&self) -> usize {
        self.created.load(Ordering::SeqCst) + self.refused.load(Ordering::SeqCst)
    }

    fn up(&self) -> Result<(), ForgeError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(ForgeError::Unavailable("connection refused".to_string()));
        }
        Ok(())
    }

    fn view(&self, pr: &mut FakePr) -> PullRequest {
        if pr.state == PrState::Open {
            if let Some(tip) = self.tip(&pr.branch) {
                pr.head = tip;
            }
            // As GitHub does: a PR whose head reached its base by a push
            // is merged.
            let on_base = self.auto_merges.load(Ordering::SeqCst)
                && !pr.head.is_empty()
                && Command::new("git")
                    .args([
                        "merge-base",
                        "--is-ancestor",
                        &pr.head,
                        &format!("refs/heads/{}", pr.target),
                    ])
                    .current_dir(&self.origin)
                    .status()
                    .is_ok_and(|status| status.success());
            if on_base {
                pr.state = PrState::Merged;
                pr.merge_commit = Some(pr.head.clone());
            }
        }
        Self::shown(pr)
    }

    /// `pr` as it was last shown, without looking at origin again.
    fn shown(pr: &FakePr) -> PullRequest {
        PullRequest {
            pr: PrRef {
                node_id: None,
                number: pr.number,
                url: format!("https://github.com/o/r/pull/{}", pr.number),
            },
            state: pr.state,
            head: pr.head.clone(),
            merge_commit: pr.merge_commit.clone(),
        }
    }

    /// GitHub's merge of `head` into `target`: a merge commit, the target
    /// first; `None` when they conflict.
    fn merge_commit(&self, target: &str, head: &str, number: u64) -> Option<String> {
        let tip = self.tip(target).unwrap();
        let out = Command::new("git")
            .args(["merge-tree", "--write-tree", &tip, head])
            .current_dir(&self.origin)
            .output()
            .unwrap();
        if !out.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let tree = stdout.lines().next().unwrap().to_string();
        let message = format!("Merge pull request #{number}");
        let commit = git(
            &self.origin,
            &["commit-tree", &tree, "-p", &tip, "-p", head, "-m", &message],
        );
        let branch = format!("refs/heads/{target}");
        git(&self.origin, &["update-ref", &branch, &commit, &tip]);
        Some(commit)
    }
}

#[async_trait]
impl Forge for FakeForge {
    async fn open_or_find(&self, request: &PrRequest<'_>) -> Result<PullRequest, ForgeError> {
        self.up()?;
        let mut prs = self.prs.lock().unwrap();
        if let Some(open) = prs
            .iter_mut()
            .find(|pr| pr.branch == request.branch && pr.state == PrState::Open)
        {
            return Ok(self.view(open));
        }
        if let Some(tip) = self.tip(request.branch) {
            if self.on(&tip, request.target) {
                self.refused.fetch_add(1, Ordering::SeqCst);
                return Err(ForgeError::Failed(format!(
                    "gh pr create: pull request create failed: GraphQL: No commits between {} and {}",
                    request.target, request.branch
                )));
            }
        }
        self.created.fetch_add(1, Ordering::SeqCst);
        let mut pr = FakePr {
            number: prs.len() as u64 + 1,
            branch: request.branch.to_string(),
            target: request.target.to_string(),
            title: request.title.to_string(),
            body: request.body.to_string(),
            state: PrState::Open,
            head: String::new(),
            merge_commit: None,
            draft: false,
            fork: false,
        };
        let view = self.view(&mut pr);
        prs.push(pr);
        Ok(view)
    }

    async fn find_open(
        &self,
        branch: &str,
        target: &str,
    ) -> Result<Option<PullRequest>, ForgeError> {
        self.up()?;
        let mut prs = self.prs.lock().unwrap();
        let open = prs
            .iter_mut()
            .find(|pr| pr.branch == branch && pr.target == target && pr.state == PrState::Open);
        Ok(open.map(|pr| self.view(pr)))
    }

    async fn merged_pr(
        &self,
        branch: &str,
        target: &str,
    ) -> Result<Option<PullRequest>, ForgeError> {
        self.up()?;
        self.merged_asks.fetch_add(1, Ordering::SeqCst);
        let mut prs = self.prs.lock().unwrap();
        let mut newest = None;
        for pr in prs
            .iter_mut()
            .filter(|pr| pr.branch == branch && pr.target == target)
        {
            let view = self.view(pr);
            if view.state == PrState::Merged {
                newest = Some(view);
            }
        }
        Ok(newest)
    }

    async fn set_default_branch(&self, branch: &str) -> Result<(), ForgeError> {
        self.up()?;
        self.default_branches
            .lock()
            .unwrap()
            .push(branch.to_string());
        Ok(())
    }

    async fn open_pulls(&self, target: &str) -> Result<Vec<OpenPull>, ForgeError> {
        self.up()?;
        let mut prs = self.prs.lock().unwrap();
        let mut open = Vec::new();
        for pr in prs.iter_mut().filter(|pr| pr.target == target) {
            let view = self.view(pr);
            if view.state == PrState::Open {
                open.push(OpenPull {
                    pr: view.pr,
                    branch: pr.branch.clone(),
                    head: view.head,
                    draft: pr.draft,
                    fork: pr.fork,
                });
            }
        }
        Ok(open)
    }

    async fn pr(&self, number: u64) -> Result<PullRequest, ForgeError> {
        self.up()?;
        let hook = self.before_merge.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().find(|pr| pr.number == number).unwrap();
        // Reads hold the PR lock, so this load and store don't race.
        let stale = self.stale_reads.load(Ordering::SeqCst);
        if stale > 0 {
            self.stale_reads.store(stale - 1, Ordering::SeqCst);
            return Ok(Self::shown(pr));
        }
        Ok(self.view(pr))
    }

    async fn revision_checks(
        &self,
        number: u64,
        head: &str,
        base: &str,
        gate: &CheckGate,
    ) -> Result<RevisionChecks, ForgeError> {
        self.up()?;
        self.required.saw(gate);
        let key = (number, head.to_string());
        self.check_reads.lock().unwrap().push(key.clone());
        let prs = self.prs.lock().unwrap();
        let pr = prs.iter().find(|pr| pr.number == number).unwrap();
        if self.tip(&pr.branch).as_deref() != Some(head)
            || self.tip(&pr.target).as_deref() != Some(base)
        {
            return Ok(RevisionChecks::HeadMoved);
        }
        let mut scripts = self.checks.lock().unwrap();
        let state = scripts.get_mut(&key).and_then(|states| {
            if states.len() > 1 {
                states.pop_front()
            } else {
                states.front().cloned()
            }
        });
        Ok(state.unwrap_or(RevisionChecks::Passed))
    }

    async fn required_checks(&self, _target: &str) -> Result<BTreeSet<String>, ForgeError> {
        self.up()?;
        self.required.read()
    }

    async fn comment(&self, number: u64, body: &str) -> Result<(), ForgeError> {
        self.up()?;
        self.comments
            .lock()
            .unwrap()
            .push((number, body.to_string()));
        Ok(())
    }

    async fn close(&self, number: u64, body: &str) -> Result<(), ForgeError> {
        self.up()?;
        self.comments
            .lock()
            .unwrap()
            .push((number, body.to_string()));
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().find(|pr| pr.number == number).unwrap();
        pr.state = PrState::Closed;
        Ok(())
    }

    async fn set_status(&self, sha: &str, state: CheckState, text: &str) -> Result<(), ForgeError> {
        self.up()?;
        self.statuses
            .lock()
            .unwrap()
            .push((sha.to_string(), state, text.to_string()));
        Ok(())
    }

    async fn merge(&self, number: u64, head: &str) -> Result<MergeOutcome, ForgeError> {
        self.up()?;
        let hook = self.before_merge.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        let mut prs = self.prs.lock().unwrap();
        let pr = prs.iter_mut().find(|pr| pr.number == number).unwrap();
        let now = self.view(pr);
        match now.state {
            PrState::Merged => return Ok(MergeOutcome::Refused("already merged".to_string())),
            PrState::Closed => return Ok(MergeOutcome::Refused("PR is closed".to_string())),
            PrState::Open => {}
        }
        if now.head != head {
            return Ok(MergeOutcome::HeadMoved { now: now.head });
        }
        let Some(sha) = self.merge_commit(&pr.target, head, number) else {
            return Ok(MergeOutcome::Refused(
                "Pull request is not mergeable".to_string(),
            ));
        };
        pr.state = PrState::Merged;
        pr.merge_commit = Some(sha.clone());
        Ok(MergeOutcome::Merged { sha })
    }
}
