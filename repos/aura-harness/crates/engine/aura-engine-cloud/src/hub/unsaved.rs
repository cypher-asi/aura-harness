//! What destroying a placed agent's machine would lose, read from the
//! machine itself: its uncommitted files and its commits on no remote.
//!
//! Inspection never wakes the machine or claims its node. A managed machine
//! needs an existing authenticated node claim; unmanaged machines use boxd
//! exec and can still be inspected when their node is down. If inspection
//! fails, only the changes saved at the last sleep are known.

use std::time::Duration;

use aura_core_types::AgentId;

use super::CloudHub;
use crate::fleet::VmState;
use crate::machine_env::WORKSPACE_DIR;
use crate::work_recovery::{WorkReply, WorkRequest};
use crate::delta::{PUBLISHED_REFS, TARGET_REFS};
use crate::workspace::HUB_HEAD_REF;

/// Lines kept of each list.
const MAX_LINES: usize = 50;
/// Separates the uncommitted files from the unpushed commits in the
/// probe's output.
const SPLIT: &str = "@@aura-unpushed@@";

/// What a machine holds that destroying it loses, as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnsavedWork {
    /// The machine
    pub machine: String,
    /// True after a report on the current mesh socket or a typed managed reply.
    /// A shell read alone is not evidence of node contact.
    pub reachable: Option<bool>,
    /// Whether the workspace was read
    pub checked: bool,
    /// Why it wasn't, when it wasn't
    pub unchecked_why: Option<String>,
    /// `git status --porcelain` lines: changed and untracked files
    pub uncommitted: Vec<String>,
    /// Commits on no remote, one line each
    pub unpushed: Vec<String>,
    /// Files of the changes saved here at the machine's last sleep, which
    /// a destroy keeps
    pub saved_at_sleep: Vec<String>,
    /// When those were saved, Unix milliseconds
    pub saved_at_ms: Option<u64>,
    /// What `/cloud destroy` warns a destroy loses
    pub loss: String,
}

impl UnsavedWork {
    /// Whether the machine was read and holds nothing a destroy loses.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.checked && self.uncommitted.is_empty() && self.unpushed.is_empty()
    }
}

impl CloudHub {
    /// What destroying placed `agent`'s machine would lose, read from the
    /// machine within `timeout`, without waking it or claiming its node.
    /// `None` for an agent not placed.
    pub async fn unsaved_work(&self, agent: AgentId, timeout: Duration) -> Option<UnsavedWork> {
        let hex = agent.to_hex();
        let (machine, loss) = self.loss_without_copy(agent)?;
        let mut work = UnsavedWork {
            machine: machine.clone(),
            loss,
            ..UnsavedWork::default()
        };
        if let Some(saved) = self.saved_patch(&hex) {
            work.saved_at_ms = Some(saved.saved_ms);
            work.saved_at_sleep = saved.patch.files.into_iter().take(MAX_LINES).collect();
        }
        let state = self.fleet.view(&hex).map(|view| view.state);
        if let Some(why) = state.as_ref().and_then(unreadable) {
            work.unchecked_why = Some(why);
            return Some(work);
        }
        let inspection = if self.managed_fleet() {
            let inspection = self.managed_inspection(&hex, &machine, timeout).await;
            if inspection.is_ok() {
                work.reachable = Some(true);
            }
            inspection
        } else {
            self.probe(&machine, timeout)
                .await
                .map(|output| parse(&output))
        };
        // Check after inspection: a socket that disconnected while Git was being
        // read no longer supplies evidence. An idle process report counts too.
        if self.reported_running(&hex).is_some() {
            work.reachable = Some(true);
        }
        match inspection {
            Ok((uncommitted, unpushed)) => {
                work.checked = true;
                work.uncommitted = uncommitted;
                work.unpushed = unpushed;
            }
            Err(why) => work.unchecked_why = Some(why),
        }
        Some(work)
    }

    async fn managed_inspection(
        &self,
        hex: &str,
        machine: &str,
        timeout: Duration,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let operation = WorkRequest::Inspect {
            member: hex.to_string(),
        };
        match self
            .managed_work_request(hex, machine, operation, timeout)
            .await
        {
            Ok(WorkReply::Inspection {
                mut uncommitted,
                mut unpushed,
            }) => {
                uncommitted.truncate(MAX_LINES);
                unpushed.truncate(MAX_LINES);
                Ok((uncommitted, unpushed))
            }
            Ok(WorkReply::Recovery { .. }) => {
                Err("the node answered with a recovery report".into())
            }
            Err(why) => Err(why.message.into()),
        }
    }

    /// The probe's output from `machine`'s shell, or why it has none.
    async fn probe(&self, machine: &str, timeout: Duration) -> Result<String, String> {
        let command = probe_command();
        let provider = self.fleet.provider();
        let ran = provider.exec(machine, &command, None, timeout);
        match tokio::time::timeout(timeout, ran).await {
            Err(_) => Err(format!("its shell didn't answer in {}s", timeout.as_secs())),
            Ok(Err(error)) => Err(format!("its shell can't be reached: {error}")),
            Ok(Ok(output)) if !output.success() => Err(format!(
                "git failed there (exit {}): {}",
                output.exit_code,
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Ok(Ok(output)) => Ok(output.stdout_text()),
        }
    }
}

/// The shell that prints the uncommitted files, [`SPLIT`], then the commits
/// that are neither on a remote nor in what the hub placed there
/// ([`HUB_HEAD_REF`]). A checkout with no remote-tracking refs would
/// otherwise list its whole history. On such a checkout the hub stands in
/// for the remote, so the branches it published ([`PUBLISHED_REFS`]) and
/// the target's commits it sent ([`TARGET_REFS`]) are excluded too. Each
/// ref is named only when it exists, so a machine without them is still
/// read.
fn probe_command() -> String {
    format!(
        "cd \"{WORKSPACE_DIR}\" && git status --porcelain && echo {SPLIT} && \
         git log --oneline -n {MAX_LINES} --branches --not --remotes \
         $(git for-each-ref --format='%(refname)' {HUB_HEAD_REF} {PUBLISHED_REFS} {TARGET_REFS})"
    )
}

/// Why a machine in `state` is not read: asleep (reading would wake it)
/// or going away.
pub(super) fn unreadable(state: &VmState) -> Option<String> {
    match state {
        VmState::Standby | VmState::Hibernated => {
            Some("it sleeps, and reading it would wake it".to_string())
        }
        VmState::Destroying => Some("it is being destroyed".to_string()),
        VmState::Provisioning => Some("it is still being created".to_string()),
        _ => None,
    }
}

/// The uncommitted files and the unpushed commits in the probe's
/// `output`.
fn parse(output: &str) -> (Vec<String>, Vec<String>) {
    let (status, log) = output.split_once(SPLIT).unwrap_or((output, ""));
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim_end)
            .filter(|line| !line.trim().is_empty())
            .take(MAX_LINES)
            .map(str::to_string)
            .collect()
    };
    (lines(status), lines(log))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_output_splits_into_files_and_commits() {
        let output = " M src/lib.rs\n?? notes.md\n@@aura-unpushed@@\nabc1234 wip\n";
        let (files, commits) = parse(output);
        assert_eq!(files, [" M src/lib.rs", "?? notes.md"]);
        assert_eq!(commits, ["abc1234 wip"]);
        assert_eq!(parse("@@aura-unpushed@@\n"), (Vec::new(), Vec::new()));
    }

    fn sh(dir: &std::path::Path, script: &str) -> String {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("sh");
        assert!(out.status.success(), "{script}: {out:?}");
        String::from_utf8(out.stdout).expect("utf-8")
    }

    /// The probe as it runs on a machine, in `dir` instead of the
    /// machine's workspace.
    fn probe_in(dir: &std::path::Path) -> (Vec<String>, Vec<String>) {
        let command = probe_command().replace(&format!("\"{WORKSPACE_DIR}\""), ".");
        parse(&sh(dir, &command))
    }

    #[test]
    fn the_probe_lists_only_commits_past_what_the_hub_placed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let commit = "git -c user.name=t -c user.email=t@t commit -q --allow-empty -m";
        sh(
            dir.path(),
            &format!("git init -q && {commit} first && {commit} second"),
        );
        // No remote and no record of what was placed: all of it is listed.
        assert_eq!(probe_in(dir.path()).1.len(), 2);

        sh(dir.path(), &format!("git update-ref {HUB_HEAD_REF} HEAD"));
        assert_eq!(probe_in(dir.path()), (Vec::new(), Vec::new()));

        sh(dir.path(), &format!("{commit} mine && touch draft"));
        let (files, commits) = probe_in(dir.path());
        assert_eq!(files, ["?? draft"]);
        assert_eq!(commits.len(), 1, "{commits:?}");
        assert!(commits[0].ends_with(" mine"), "{commits:?}");
    }

    #[test]
    fn a_sleeping_or_vanishing_machine_is_not_read() {
        assert!(unreadable(&VmState::Hibernated).is_some());
        assert!(unreadable(&VmState::Destroying).is_some());
        assert!(
            unreadable(&VmState::Claiming).is_none(),
            "a stuck claim is read"
        );
        assert!(unreadable(&VmState::Error("x".into())).is_none());
    }
}
