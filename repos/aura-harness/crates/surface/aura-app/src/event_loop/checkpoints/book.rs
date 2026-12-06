//! What the app knows of each member's unshipped work: what its last
//! checkpoint read, when one was last confirmed, and how many failed since
//! (R4). Filled by every checkpoint the service takes; not kept across
//! restarts, since every member is checkpointed once each app run.

use super::config::CheckpointConfig;
use crate::event_loop::subagents::lock;
use aura_core_types::AgentId;
use aura_engine_cloud::hub::CheckpointResult;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

/// One member's entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WorkEntry {
    /// Its branch's tip, at the last read
    pub(crate) head: Option<String>,
    /// Commits on no remote branch, at the last read
    pub(crate) ahead: usize,
    /// Changed and untracked files, at the last read
    pub(crate) dirty: usize,
    /// Whether the last read was confirmed saved
    pub(crate) covered: bool,
    /// The last confirmed checkpoint and when it was confirmed, Unix ms
    pub(crate) confirmed: Option<(String, u64)>,
    /// Since when changes nothing confirmed covers are known, Unix ms
    pub(crate) unsaved_since: Option<u64>,
    /// Checkpoints failed in a row
    pub(crate) failures: u32,
    /// Why the last one failed
    pub(crate) last_error: Option<String>,
    /// Files of its checkpoints that look like they hold a secret
    pub(crate) flagged: Vec<String>,
    /// Untracked files its last checkpoint left out
    pub(crate) skipped: Vec<String>,
    /// When the last checkpoint was tried, Unix ms
    pub(crate) tried_at: u64,
    /// Its project's settings, as of the last checkpoint
    pub(crate) config: CheckpointConfig,
}

impl WorkEntry {
    /// Whether it had anything unshipped at the last read.
    pub(crate) const fn has_work(&self) -> bool {
        self.ahead > 0 || self.dirty > 0
    }

    /// Whether its work is at risk at `now`: it has work, and its
    /// checkpoints failed `failures_before_at_risk` times in a row, or
    /// nothing confirmed covers it for longer than `at_risk_minutes`
    /// (while it works, a confirmation that old no longer covers it).
    pub(crate) fn at_risk(&self, now_ms: u64, working: bool) -> bool {
        let config = &self.config;
        if !self.has_work() {
            return false;
        }
        if self.failures >= config.failures_before_at_risk {
            return true;
        }
        let limit = config.at_risk_minutes.saturating_mul(60_000);
        let since = if self.covered {
            self.confirmed
                .as_ref()
                .map(|(_, at)| *at)
                .filter(|_| working)
        } else {
            self.unsaved_since
        };
        since.is_some_and(|since| now_ms.saturating_sub(since) > limit)
    }

    /// Take in how a checkpoint tried at `now_ms` went.
    fn record(&mut self, result: &CheckpointResult, now_ms: u64) {
        self.tried_at = now_ms;
        match result {
            Ok(saved) => {
                self.head = Some(saved.head.clone()).filter(|head| !head.is_empty());
                self.ahead = saved.ahead.len();
                self.dirty = saved.dirty.len();
                self.covered = true;
                self.confirmed = Some((saved.sha.clone(), now_ms));
                self.unsaved_since = None;
                self.failures = 0;
                self.last_error = None;
                self.skipped.clone_from(&saved.skipped);
                for path in &saved.flagged {
                    if !self.flagged.contains(path) {
                        self.flagged.push(path.clone());
                    }
                }
            }
            Err(failed) => {
                if failed.branch.is_some() {
                    self.head.clone_from(&failed.head);
                    self.ahead = failed.ahead.len();
                    self.dirty = failed.dirty.len();
                }
                if self.covered || self.unsaved_since.is_none() {
                    self.unsaved_since = Some(now_ms);
                }
                self.covered = false;
                self.failures += 1;
                self.last_error = Some(format!("{}: {}", failed.kind.as_str(), failed.message));
            }
        }
    }
}

/// Every member's entry.
#[derive(Default)]
pub(crate) struct CheckpointBook {
    entries: Mutex<HashMap<AgentId, WorkEntry>>,
}

impl CheckpointBook {
    /// Take in how `member`'s checkpoint tried at `now_ms` went. Returns
    /// the files newly flagged as holding a secret.
    pub(crate) fn record(
        &self,
        member: AgentId,
        result: &CheckpointResult,
        now_ms: u64,
        config: CheckpointConfig,
    ) -> Vec<String> {
        let mut entries = lock(&self.entries);
        let entry = entries.entry(member).or_default();
        entry.config = config;
        let before = entry.flagged.clone();
        entry.record(result, now_ms);
        entry
            .flagged
            .iter()
            .filter(|path| !before.contains(path))
            .cloned()
            .collect()
    }

    /// `member`'s entry, if it was ever checkpointed.
    pub(crate) fn entry(&self, member: AgentId) -> Option<WorkEntry> {
        lock(&self.entries).get(&member).cloned()
    }

    /// Whether `member`'s last checkpoint was confirmed and nothing has
    /// failed since.
    pub(crate) fn covered(&self, member: AgentId) -> bool {
        self.entry(member).is_some_and(|entry| entry.covered)
    }

    /// `member`'s work as `get_agent_state` and `channel_tasks` show it.
    pub(crate) fn json(&self, member: AgentId, now_ms: u64, working: bool) -> Option<Value> {
        let entry = self.entry(member)?;
        let mut work = json!({
            "ahead": entry.ahead,
            "dirty": entry.dirty,
            "last_checkpoint_at": entry.confirmed.as_ref().and_then(|(_, at)| rfc3339(*at)),
            "last_checkpoint": entry.confirmed.as_ref().map(|(sha, _)| short(sha)),
            "at_risk": entry.at_risk(now_ms, working),
        });
        if let Some(error) = entry.last_error.as_deref().filter(|_| !entry.covered) {
            work["checkpoint_failed"] = json!(error.chars().take(200).collect::<String>());
        }
        if !entry.flagged.is_empty() {
            work["flagged_secrets"] = json!(entry.flagged);
        }
        Some(work)
    }

    /// The words `<members_now>` and the member's row add when its work
    /// is at risk at `now_ms`.
    pub(crate) fn at_risk_line(
        &self,
        member: AgentId,
        now_ms: u64,
        working: bool,
    ) -> Option<String> {
        let entry = self.entry(member)?;
        if !entry.at_risk(now_ms, working) {
            return None;
        }
        let saved = entry.confirmed.as_ref().map_or_else(
            || "no checkpoint yet".to_string(),
            |(_, at)| {
                format!(
                    "last checkpoint {} min ago",
                    now_ms.saturating_sub(*at) / 60_000
                )
            },
        );
        let mut line = format!(
            "work at risk: {} commit(s), {} file(s) unsaved, {saved}",
            entry.ahead, entry.dirty
        );
        if let Some(error) = entry.last_error.as_deref().filter(|_| !entry.covered) {
            let error: String = error.chars().take(80).collect();
            line.push_str(&format!(" ({error})"));
        }
        Some(line)
    }
}

/// `ms` as an RFC 3339 time.
fn rfc3339(ms: u64) -> Option<String> {
    let ms = i64::try_from(ms).ok()?;
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// The first 8 characters of a commit id.
pub(crate) fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}
