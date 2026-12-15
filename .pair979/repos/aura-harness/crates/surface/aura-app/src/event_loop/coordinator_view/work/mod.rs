//! A coordinator's tools for its members' unshipped work
//! (`docs/unshipped-work.md`): `checkpoint_now` (R6.1), `unsaved_work`
//! (R6.2) and `recover_work` (R5.2).
//!
//! ## Invariants
//!
//! - Only a channel's coordinator (or a lead, for its team) acts, and only
//!   on members of its channel; `recover_work` also reads archived ones.
//! - Nothing here ships: checkpoints live under `refs/aura/wip/*`, never
//!   on a branch or in the merge queue.
//! - A recovery never overwrites a member's uncommitted work: the restore
//!   it leads to refuses a workspace with changes of its own.

use crate::agent_definitions::{
    CHECKPOINT_NOW_TOOL_NAME, RECOVER_WORK_TOOL_NAME, UNSAVED_WORK_TOOL_NAME,
};
use crate::event_loop::checkpoints::{self, restore, Place, Why};
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::{inbox, HubLink};
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine_cloud::fleet::KeptMachine;
use aura_engine_cloud::hub::{CheckpointResult, KeptCheckpoint};
use aura_exec_tools::git_tool::checkpoint::{
    adopt, checkpoint, list_checkpoints, CheckpointRequest, Listed,
};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Most checkpoints `recover_work` lists.
const LISTED: usize = 20;
/// What `recover_work`'s `pick` names to restore a kept worktree.
const WORKTREE: &str = "worktree";

/// The tools' definitions, which a coordinator's turns offer.
#[must_use]
pub(crate) fn definitions() -> Vec<ToolDefinition> {
    let member = json!({"type": "object", "properties": {"member": {"type": "string"}}, "required": ["member"]});
    vec![
        ToolDefinition::new(
            CHECKPOINT_NOW_TOOL_NAME,
            "Save a member's unshipped work to the remote now; answers once confirmed, or why not.",
            member,
        ),
        ToolDefinition::new(
            UNSAVED_WORK_TOOL_NAME,
            "List your members with commits or changes no confirmed checkpoint covers.",
            json!({"type": "object", "properties": {}}),
        ),
        ToolDefinition::new(
            RECOVER_WORK_TOOL_NAME,
            "A member's (archived too) checkpoints, kept worktree and kept cloud machines. With \
             `pick` (a checkpoint sha, `worktree`, or a kept machine's name) it becomes the \
             newest checkpoint of `into` (default the member), restored before its next turn.",
            json!({"type": "object", "properties": {
                "member": {"type": "string"},
                "pick": {"type": "string"},
                "into": {"type": "string"}
            }, "required": ["member"]}),
        ),
    ]
}

/// Which of the three a [`WorkTool`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkKind {
    CheckpointNow,
    UnsavedWork,
    RecoverWork,
}

impl WorkKind {
    pub const ALL: [Self; 3] = [Self::CheckpointNow, Self::UnsavedWork, Self::RecoverWork];

    const fn name(self) -> &'static str {
        match self {
            Self::CheckpointNow => CHECKPOINT_NOW_TOOL_NAME,
            Self::UnsavedWork => UNSAVED_WORK_TOOL_NAME,
            Self::RecoverWork => RECOVER_WORK_TOOL_NAME,
        }
    }
}

/// `checkpoint_now`, `unsaved_work` or `recover_work`.
pub struct WorkTool {
    link: HubLink,
    kind: WorkKind,
}

impl WorkTool {
    #[must_use]
    pub fn new(link: HubLink, kind: WorkKind) -> Self {
        Self { link, kind }
    }
}

#[derive(Debug, Default, Deserialize)]
struct Args {
    #[serde(default)]
    member: Option<String>,
    #[serde(default)]
    pick: Option<String>,
    #[serde(default)]
    into: Option<String>,
}

#[async_trait]
impl Tool for WorkTool {
    fn name(&self) -> &str {
        self.kind.name()
    }

    fn definition(&self) -> ToolDefinition {
        definitions()
            .into_iter()
            .find(|definition| definition.name == self.kind.name())
            .unwrap_or_else(|| ToolDefinition::new(self.kind.name(), "", json!({"type": "object"})))
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = self.kind.name();
        let args: Args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let answer = match (ctx.caller_agent_id, self.link.hub()) {
            (Some(caller), Some(hub)) => self.run(&hub, caller, &args).await,
            _ => Err("only a channel's coordinator acts on its members' work".to_string()),
        };
        Ok(match answer {
            Ok(body) => ToolResult::success(name, body.to_string()),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

impl WorkTool {
    async fn run(
        &self,
        hub: &Arc<AgentHub>,
        caller: AgentId,
        args: &Args,
    ) -> Result<Value, String> {
        let channel = super::viewed_channel(hub, caller)
            .await
            .ok_or("only a channel's coordinator acts on its members' work")?;
        let named = || args.member.as_deref().ok_or("name the `member`");
        match self.kind {
            WorkKind::UnsavedWork => Ok(unsaved(hub, &channel).await),
            WorkKind::CheckpointNow => {
                let (member, name) = inbox::channel_member(hub, caller, named()?).await?;
                checkpoint_now(hub, member, &name).await
            }
            WorkKind::RecoverWork => recover(hub, caller, named()?, args).await,
        }
    }
}

/// `checkpoint_now` of `member`.
async fn checkpoint_now(hub: &AgentHub, member: AgentId, name: &str) -> Result<Value, String> {
    match checkpoints::checkpoint_member(hub, member, Why::Asked, true).await {
        None => Err(format!(
            "{name}'s work isn't checkpointed: it has no worktree or machine of its own"
        )),
        Some(Ok(saved)) => Ok(json!({
            "member": name,
            "saved": true,
            "checkpoint": saved.sha,
            "branch": saved.branch,
            "unpushed_commits": saved.ahead.len(),
            "changed_files": saved.dirty.len(),
            "skipped": saved.skipped,
            "flagged_secrets": saved.flagged,
        })),
        Some(Err(failed)) => Err(format!("{name}: {}", checkpoints::unsaved_text(&failed))),
    }
}

/// `unsaved_work` of channel `channel`.
async fn unsaved(hub: &AgentHub, channel: &str) -> Value {
    let members = crate::event_loop::channels::member_ids(hub, channel)
        .await
        .unwrap_or_default();
    let book = &hub.coordinated.checkpoints.book;
    let mut rows = Vec::new();
    for member in members {
        if checkpoints::place_of(hub, member).is_none() {
            continue;
        }
        let entry = book.entry(member);
        if entry.as_ref().is_some_and(|e| e.covered || !e.has_work()) {
            continue;
        }
        let name = lock(&hub.registry)
            .find(member)
            .map_or_else(|| member.to_hex(), |found| found.name.clone());
        let work = checkpoints::work_json(hub, member).unwrap_or_else(|| json!({"checked": false}));
        rows.push(json!({"member": name, "work": work}));
    }
    json!({ "unsaved": rows })
}

/// `recover_work` of `member_name`, read by its coordinator `caller`.
async fn recover(
    hub: &Arc<AgentHub>,
    caller: AgentId,
    member_name: &str,
    args: &Args,
) -> Result<Value, String> {
    let (member, name) = match inbox::channel_member(hub, caller, member_name).await {
        Ok(found) => found,
        Err(_) => inbox::archived_member(hub, caller, member_name).await?,
    };
    let sources = Sources::of(hub, member).await?;
    let Some(pick) = args.pick.as_deref() else {
        return Ok(sources.listing(&name));
    };
    let into = match args.into.as_deref() {
        Some(into) => inbox::channel_member(hub, caller, into).await?.0,
        None => member,
    };
    let result = sources
        .take(hub, pick, into)
        .await
        .map_err(|why| format!("{why} of {name}"))?;
    audit_recover(member, into, pick, &result);
    let saved = result
        .map_err(|failed| format!("not recovered: {}", checkpoints::unsaved_text(&failed)))?;
    let restored = restore_next(hub, into).await;
    Ok(json!({
        "recovered": saved.sha,
        "branch": saved.branch,
        "into": lock(&hub.registry).find(into).map(|a| a.name.clone()),
        "restore": restored,
    }))
}

/// Where a member's work can be recovered from (R5).
struct Sources {
    /// Its project's folder, where its checkpoints are fetched
    folder: PathBuf,
    /// Its checkpoints, newest first
    listed: Vec<Listed>,
    /// Its worktrees kept here
    worktrees: Vec<PathBuf>,
    /// Its cloud machines kept for recovery
    machines: Vec<KeptMachine>,
}

impl Sources {
    /// `member`'s.
    async fn of(hub: &AgentHub, member: AgentId) -> Result<Self, String> {
        let folder = lock(&hub.registry)
            .project_of(member)
            .map(|project| project.folder.clone())
            .ok_or("it has no project")?;
        let listed = list_checkpoints(&folder, &member.to_hex())
            .await
            .map_err(|failed| format!("its checkpoints couldn't be read: {}", failed.message))?;
        let worktrees = crate::event_loop::agents::kept_worktrees(hub, &[member])
            .into_iter()
            .map(|(_, path)| path)
            .collect();
        let machines = match checkpoints::cloud_of(hub) {
            Some(cloud) => cloud.kept_machines(member).await.unwrap_or_else(|error| {
                tracing::debug!(member = %member.to_hex(), %error, "Could not list a member's kept machines");
                Vec::new()
            }),
            None => Vec::new(),
        };
        Ok(Self {
            folder,
            listed,
            worktrees,
            machines,
        })
    }

    /// Make `pick` the newest checkpoint of `into`: a kept worktree or
    /// machine checkpointed for it, or a checkpoint adopted.
    ///
    /// # Errors
    /// When nothing is named `pick`.
    async fn take(
        &self,
        hub: &AgentHub,
        pick: &str,
        into: AgentId,
    ) -> Result<CheckpointResult, String> {
        if pick == WORKTREE {
            let worktree = self.worktrees.first().ok_or("no kept worktree")?;
            return Ok(checkpoint(worktree, &CheckpointRequest::new(into.to_hex())).await);
        }
        if let Some(machine) = self.machines.iter().find(|m| m.name == pick) {
            let cloud = checkpoints::cloud_of(hub)
                .ok_or("the cloud isn't connected to wake kept machine")?;
            // The recipient's project names the repository its checkpoint
            // may go to; the hub checks the kept machine's origin against it.
            let project_dir = lock(&hub.registry)
                .project_of(into)
                .map_or_else(|| self.folder.clone(), |project| project.folder.clone());
            let kept = KeptCheckpoint {
                machine: &machine.name,
                into,
                project_dir: &project_dir,
                max_mb: checkpoints::config_of(hub, into).max_checkpoint_mb,
                timeout: checkpoints::CLOUD_LIMIT,
            };
            return Ok(cloud.checkpoint_kept(&kept).await);
        }
        let found = self
            .listed
            .iter()
            .find(|l| l.sha.starts_with(pick))
            .ok_or_else(|| format!("no checkpoint or kept machine {pick}"))?;
        let now = aura_core_types::time::now_ms();
        Ok(adopt(&self.folder, &found.sha, &into.to_hex(), now).await)
    }

    /// What `recover_work` lists of `name`'s.
    fn listing(&self, name: &str) -> Value {
        let listed = &self.listed;
        json!({
            "member": name,
            "checkpoints": listed.iter().take(LISTED).map(|l| json!({
                "sha": l.sha,
                "taken_ms": l.at_ms,
                "branch": l.branch,
                "head": l.head,
                "uncommitted_files": l.files,
            })).collect::<Vec<_>>(),
            "more": listed.len().saturating_sub(LISTED),
            "kept_worktrees": self.worktrees.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "kept_machines": self.machines.iter().map(|m| json!({
                "name": m.name,
                "was": m.was,
                "kept_until_ms": m.until_ms,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Write a recovery of `from`'s work, `pick`, into `into` to the app log
/// of both (R8): the checkpoint it made `into`'s newest, or why not.
pub(crate) fn audit_recover(from: AgentId, into: AgentId, pick: &str, result: &CheckpointResult) {
    checkpoints::audit(into, Why::Recover, result);
    let sha = result.as_ref().map_or("-", |saved| saved.sha.as_str());
    tracing::info!(
        member = %into.to_hex(), from = %from.to_hex(), pick, sha, recovered = result.is_ok(),
        "recover_work: a member's work was recovered into a member"
    );
}

/// Have `member` restore its newest checkpoint: on its idle cloud machine
/// now, else before its next turn here. Says which.
async fn restore_next(hub: &AgentHub, member: AgentId) -> String {
    match checkpoints::place_of(hub, member) {
        Some(Place::Cloud(cloud)) if !hub.is_working(member) => {
            restore::restore_cloud(&cloud, member).await;
            "restored on its machine now; its next turn is told".to_string()
        }
        Some(Place::Cloud(_)) => "it is working: it restores when next placed".to_string(),
        Some(Place::Local(_)) => {
            lock(&hub.coordinated.checkpoints.restored).remove(&member);
            "restored before its next turn".to_string()
        }
        None => "restored when it next starts on a machine or worktree".to_string(),
    }
}

#[cfg(test)]
mod tests;
