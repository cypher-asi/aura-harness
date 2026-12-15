//! A landing: one change that reached the target branch, with what is
//! known of where it came from.

use aura_exec_merge_queue::{MergeEntry, MergeStatus};

/// The trailer a queue merge commit names its entry with:
/// `Aura-Queue-Entry: q1238 <branch> <head>`.
const ENTRY_TRAILER: &str = "Aura-Queue-Entry:";
/// The subject of a GitHub merge: `Merge pull request #12 from owner/branch`.
const PR_MERGE: &str = "Merge pull request #";

/// One change that landed on the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    /// The commit that brought it onto the target
    pub commit: String,
    /// When it landed, in ms since the Unix epoch
    pub landed_ms: u64,
    /// The branch that was merged, when known
    pub branch: Option<String>,
    /// The merge queue's entry, when it came through the queue
    pub entry: Option<String>,
    /// Its PR's number, when known
    pub pr: Option<u64>,
    /// The code of the agent that wrote it (`RUS554`), when known
    pub author: Option<String>,
    /// The merge commit's subject
    pub subject: String,
}

impl Landing {
    /// The landing of `entry`, when it merged and its merge commit is
    /// known.
    #[must_use]
    pub fn from_entry(entry: &MergeEntry) -> Option<Self> {
        if entry.status != MergeStatus::Merged {
            return None;
        }
        let commit = entry.merged.clone().filter(|sha| !sha.is_empty())?;
        let landed_ms = entry
            .finished_at
            .and_then(|at| u64::try_from(at.timestamp_millis()).ok())
            .unwrap_or_else(aura_core_types::time::now_ms);
        let author = author_of(&entry.branch).or_else(|| entry.origin.agent_name.clone());
        Some(Self {
            commit,
            landed_ms,
            branch: Some(entry.branch.clone()),
            entry: Some(entry.id.to_string()),
            pr: entry.pr.as_ref().map(|pr| pr.number),
            author,
            subject: format!("Merge {} ({})", entry.branch, entry.id),
        })
    }

    /// The landing a commit of the target's first-parent history is:
    /// `None` for a merge of the target into itself, which lands nothing.
    #[must_use]
    pub fn from_history(commit: &str, landed_ms: u64, subject: &str, body: &str) -> Option<Self> {
        if is_sync_merge(subject) {
            return None;
        }
        let mut landing = Self {
            commit: commit.to_string(),
            landed_ms,
            branch: None,
            entry: None,
            pr: None,
            author: None,
            subject: subject.trim().to_string(),
        };
        if let Some((entry, branch)) = queue_trailer(body) {
            landing.entry = Some(entry);
            landing.branch = Some(branch);
        } else if let Some((pr, branch)) = pr_merge(subject) {
            landing.pr = Some(pr);
            landing.branch = Some(branch);
        }
        landing.author = landing.branch.as_deref().and_then(author_of);
        Some(landing)
    }
}

/// Whether `subject` merges the target (or another branch's copy of it)
/// into itself: `Merge branch 'main' ...`, `Merge remote-tracking branch
/// 'origin/main' ...`, `Merge origin/main into ...`.
#[must_use]
pub fn is_sync_merge(subject: &str) -> bool {
    let subject = subject.trim();
    [
        "Merge branch '",
        "Merge remote-tracking branch '",
        "Merge origin/",
    ]
    .iter()
    .any(|start| subject.starts_with(start))
}

/// The entry and branch the queue trailer in `body` names.
fn queue_trailer(body: &str) -> Option<(String, String)> {
    let line = body
        .lines()
        .find_map(|line| line.trim().strip_prefix(ENTRY_TRAILER))?;
    let mut words = line.split_whitespace();
    let entry = words.next()?.to_string();
    let branch = words.next()?.to_string();
    Some((entry, branch))
}

/// The PR number and branch of a GitHub merge's subject.
fn pr_merge(subject: &str) -> Option<(u64, String)> {
    let rest = subject.trim().strip_prefix(PR_MERGE)?;
    let (number, rest) = rest.split_once(' ')?;
    let number = number.parse().ok()?;
    let from = rest.strip_prefix("from ")?.trim();
    // `owner/aura/fix-x-rus1`: the branch is what follows the owner.
    let branch = from.split_once('/').map_or(from, |(_, branch)| branch);
    Some((number, branch.to_string()))
}

/// The agent code an agent's branch ends in: `aura/fix-scroll-rus12`
/// gives `RUS12`. `None` when its last segment isn't letters then digits.
#[must_use]
pub fn author_of(branch: &str) -> Option<String> {
    let name = branch.rsplit('/').next()?;
    let code = name.rsplit('-').next()?;
    let letters = code.chars().take_while(char::is_ascii_alphabetic).count();
    let (head, digits) = code.split_at(letters);
    let valid = (2..=6).contains(&head.len())
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && name.len() > code.len();
    valid.then(|| code.to_ascii_uppercase())
}

#[cfg(test)]
mod tests;
