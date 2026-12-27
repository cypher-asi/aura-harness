//! A branch a cloud machine shipped without an `origin` to push to,
//! brought home and published.
//!
//! A managed machine's workspace has no remote and holds no credential,
//! so `git_ship` there commits and reports a push with no remote. Before
//! the merge queue takes such a push ([`CloudHub::ship_home`], asked by
//! the node during the ship or, for an older node, by the queue's
//! admission), the hub gets the
//! branch from the machine's node, keeps its commits in the project
//! ([`delta::fetch_shipped`]) and pushes it to the project's `origin`
//! using the desktop login or a cloud hub's repository-scoped member grant.
//!
//! # Invariants
//!
//! - Only a branch of the agent's is taken: its pinned one or a task
//!   branch with its code, as the push guard has it.
//! - The commit must be on the branch the machine sent, or, when the
//!   machine has nothing new, on `origin` already: a machine can't have
//!   a commit only this computer has published under its branch's name.
//!   A commit the project already holds under some other ref is still
//!   the machine's to ship when the machine sends it.
//! - No branch, index or working tree file of the project changes.
//! - No credential goes to the machine. The cloud hub can only publish
//!   with a fresh member grant for the verified placement repository.

use std::path::Path;
use std::time::Duration;

use aura_core_protocol::cloud::{ShipHome, ShippedHome};
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_exec_merge_queue::{QueuedPush, RepoPaths};
use aura_exec_tools::git_tool::{
    allowed_by_pin, publish_branch, GithubGrant, Published, PushPolicy,
};

use super::super::node_client::NO_BUNDLE_ROUTE;
use super::super::{CloudHub, PlacedAgent, LOCAL_GIT_TIMEOUT};
use crate::{delta, workspace, BootReporter, CloudError, CloudResult};

/// The remote a published branch is queued from.
const ORIGIN: &str = "origin";
/// The push of a shipped branch: two tries of a minute each.
const PUBLISH: PushPolicy = PushPolicy {
    per_attempt_timeout: Duration::from_secs(60),
    attempts: 2,
};

fn refused(project: &Path, message: impl Into<String>) -> CloudError {
    CloudError::Repo {
        project: project.to_path_buf(),
        message: message.into(),
    }
}

/// Run blocking git work on the project, within [`LOCAL_GIT_TIMEOUT`].
pub(in crate::hub) async fn blocking<T: Send + 'static>(
    what: &'static str,
    work: impl FnOnce() -> T + Send + 'static,
) -> CloudResult<T> {
    match tokio::time::timeout(LOCAL_GIT_TIMEOUT, tokio::task::spawn_blocking(work)).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(err)) => Err(CloudError::io(what, std::io::Error::other(err.to_string()))),
        Err(_) => Err(CloudError::io(
            what,
            std::io::Error::new(std::io::ErrorKind::TimedOut, "git took too long"),
        )),
    }
}

impl CloudHub {
    /// Bring the branch of `push`, which `agent` shipped on a machine
    /// without `origin`, into its project and publish it. Returns the
    /// push as the merge queue takes it: from `origin` once it is there,
    /// unchanged for a project that has no `origin` (its commits are in
    /// the project by then).
    ///
    /// # Errors
    ///
    /// When `agent` is not placed, the branch is not its own, its node
    /// can't be asked, the branch can be read neither as a bundle nor
    /// from the machine's object files ([`super::loose`]), the commit is
    /// not on the branch, or `origin` refuses the push.
    pub async fn ship_home(&self, agent: AgentId, push: &QueuedPush) -> CloudResult<QueuedPush> {
        let _transfer = self
            .grant_backed()
            .then(|| self.lock_transfer(agent))
            .transpose()?;
        let hex = agent.to_hex();
        let placed = self.placements.lock().agents.get(&hex).cloned();
        let placed = placed.ok_or_else(|| CloudError::NotFound {
            what: "cloud placement",
            name: hex.clone(),
        })?;
        check_is_the_agents(&placed, push)?;
        if self.grant_backed() && !self.placed_by_current_user(&hex) {
            return Err(refused(
                &placed.project_dir,
                "another operator owns this placement",
            ));
        }
        let node = self.awake_node(&hex, &BootReporter::none()).await?;
        let has_origin = match node.branch_bundle(&push.branch).await {
            Ok(bundle) => self.take_in(&hex, &placed, push, bundle).await?,
            // A node from before the bundle route: its object files.
            Err(err) if lacks_bundle_route(&err) => {
                super::loose::take_loose(&node, &placed.project_dir, push).await?
            }
            Err(err) => return Err(err),
        };
        if !has_origin {
            if self.grant_backed() {
                return Err(refused(
                    &placed.project_dir,
                    "a cloud queue requires a GitHub origin",
                ));
            }
            tracing::info!(agent = %hex, branch = %push.branch, head = %push.head, "kept a shipped branch in a project without origin");
            return Ok(push.clone());
        }
        let project = &placed.project_dir;
        let repo = RepoPaths::of(project)
            .await
            .map_err(|err| refused(project, err.to_string()))?;
        let how = self.relay_branch(&hex, &placed, &repo.top, push).await?;
        tracing::info!(agent = %hex, branch = %push.branch, head = %push.head, ?how, "published a branch its machine shipped");
        Ok(QueuedPush {
            remote: Some(ORIGIN.to_string()),
            ..push.clone()
        })
    }

    async fn relay_branch(
        &self,
        hex: &str,
        placed: &PlacedAgent,
        top: &Path,
        push: &QueuedPush,
    ) -> CloudResult<Published> {
        let publish = if self.grant_backed() {
            let expected = placed.repo.as_ref().ok_or_else(|| {
                refused(
                    top,
                    "no GitHub repository was recorded for this managed placement",
                )
            })?;
            let slug = aura_exec_merge_queue::forge::origin_slug(top)
                .await
                .filter(|slug| slug.to_string() == expected.full_name())
                .ok_or_else(|| refused(top, "GitHub origin changed since placement"))?;
            let sync = self.repo_sync();
            if sync.binding(expected).await?.is_none() {
                sync.lease_read_token(expected).await?;
            }
            let token = sync.member_relay_token(expected).await?;
            if !self.placed_by_current_user(hex) {
                return Err(refused(top, "agent placement changed before publication"));
            }
            GithubGrant { repo: slug, token }
                .publish(top, &push.branch, &push.head, PUBLISH)
                .await
        } else {
            publish_branch(top, &push.branch, &push.head, PUBLISH).await
        };
        publish.map_err(|err| refused(top, format!("could not publish {}: {err}", push.branch)))
    }

    /// Keep `bundle`'s commits in `placed`'s project and check that the
    /// pushed commit is among them; with no bundle (the machine has
    /// nothing past what the hub seeded), that the project has it and
    /// `origin` does too. Returns whether the project has an `origin`.
    async fn take_in(
        &self,
        hex: &str,
        placed: &PlacedAgent,
        push: &QueuedPush,
        bundle: Option<super::super::node_client::BranchBundle>,
    ) -> CloudResult<bool> {
        let project = placed.project_dir.clone();
        let (branch, head) = (push.branch.clone(), push.head.clone());
        let Some(bundle) = bundle else {
            let checked = move || already_there(&project, &branch, &head);
            return blocking("check the shipped commit", checked).await?;
        };
        let dir = self.home.join(hex);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|err| CloudError::io("save the shipped branch", err))?;
        let path = dir.join(format!("shipped-{}.bundle", now_ms()));
        tokio::fs::write(&path, bundle.bytes)
            .await
            .map_err(|err| CloudError::io("save the shipped branch", err))?;
        let file = path.clone();
        let taken = blocking("fetch the shipped branch", move || {
            delta::fetch_shipped(&project, &file, &branch, &head)
                .map(|()| delta::origin_url(&project).is_some())
        })
        .await;
        // Its commits are in the project now, or the bundle was no use.
        let _ = tokio::fs::remove_file(&path).await;
        taken?
    }
}

impl CloudHub {
    /// A node's [`SHIP_HOME_CALL`](aura_core_protocol::cloud::SHIP_HOME_CALL)
    /// for agent `hex`: publish the branch its `args` name
    /// ([`Self::ship_home`]) and answer where it is now.
    ///
    /// # Errors
    ///
    /// Why the branch was not published, for the agent to read.
    pub(in crate::hub) async fn ship_home_call(
        &self,
        hex: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let asked: ShipHome = serde_json::from_value(args)
            .map_err(|_| "a ship needs the branch and the commit".to_string())?;
        let agent = AgentId::from_hex(hex).map_err(|_| "not an agent id".to_string())?;
        let push = QueuedPush {
            branch: asked.branch,
            head: asked.head,
            remote: None,
        };
        let queued = self.ship_home(agent, &push).await.map_err(|err| {
            tracing::warn!(agent = %hex, branch = %push.branch, error = %err, "could not publish a branch its machine shipped");
            err.to_string()
        })?;
        let answer = ShippedHome {
            remote: queued.remote,
        };
        serde_json::to_value(answer).map_err(|err| err.to_string())
    }
}

/// Whether `err` is a node saying it has no bundle route.
fn lacks_bundle_route(err: &CloudError) -> bool {
    matches!(err, CloudError::Node { message, .. } if message == NO_BUNDLE_ROUTE)
}

/// With nothing new on the machine's `branch`: whether `project` has an
/// `origin`, once `head` is known to be in the project and, when there
/// is an `origin`, on it. Blocking.
pub(super) fn already_there(project: &Path, branch: &str, head: &str) -> CloudResult<bool> {
    let has_origin = delta::origin_url(project).is_some();
    if delta::has_commit(project, head) && (!has_origin || delta::on_origin(project, head)) {
        return Ok(has_origin);
    }
    Err(refused(
        project,
        format!(
            "the machine has nothing new on {branch}, and its commit {head} is not one origin \
             has"
        ),
    ))
}

/// Refuse a push that names a branch other than the agent's own, or
/// something that is no commit id.
fn check_is_the_agents(placed: &PlacedAgent, push: &QueuedPush) -> CloudResult<()> {
    let project = &placed.project_dir;
    let Some(pin) = placed.branch.as_deref() else {
        return Err(refused(
            project,
            "the agent was placed before agents had branches of their own; place it again",
        ));
    };
    if !workspace::is_branch_name(&push.branch) || !allowed_by_pin(&push.branch, pin) {
        return Err(refused(
            project,
            format!(
                "{:?} is not a branch of this agent's ({pin}, or another aura/<task>-<code> \
                 with its code)",
                push.branch
            ),
        ));
    }
    if !workspace::is_object_id(&push.head) {
        return Err(refused(
            project,
            format!("{:?} is not a commit id", push.head),
        ));
    }
    Ok(())
}
