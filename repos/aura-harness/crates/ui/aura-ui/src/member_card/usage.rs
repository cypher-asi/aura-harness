//! The last block of a member's card: what its session used and where it
//! works, one fact a line, a muted label padded to [`FACT_LABEL_COLUMNS`]
//! before each value:
//!
//! ```text
//! Model    claude-opus-4-1
//! Tokens   12.4k in · 3.1k out
//! Cache    1.2M read · 84.0k write
//! Cost     $1.24
//! Session  1h 12m
//! Machine  €0.4210 · €0.0510/h
//! Repo     cypher-asi/aura-harness
//! Branch   aura/member-card
//! ```
//!
//! `Machine` is what the member's cloud machine has cost so far, in the
//! currency boxd bills in (not added to the models' Cost, priced in
//! USD), then what it costs per hour, or `asleep`; a member placed on
//! no machine has no such line.
//!
//! What isn't known says so instead of a number: [`NO_CALLS`] in place
//! of the usage lines before the UI knows of a model call, [`NOT_PRICED`]
//! for a cost no call had a price for, and [`NO_WORKSPACE`] when neither
//! repo nor branch is known. A line whose value alone is unknown (the
//! session's start, the models of an old checkpoint, the repo when the
//! branch is known) is left out.

use super::MemberCard;
use crate::format::{format_duration, format_tokens};
use crate::host::MachineCostView;
use crate::workspace::WorkspaceView;

/// What a member's session used, as its card shows it: the HUD's totals
/// of the agent, with its cost already written out.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemberUsage {
    /// Models the calls went to, first use first
    pub models: Vec<String>,
    /// Prompt tokens neither read from nor written to the cache
    pub input_tokens: u64,
    /// Output tokens
    pub output_tokens: u64,
    /// Prompt tokens read from the cache
    pub cache_read_tokens: u64,
    /// Prompt tokens written to the cache
    pub cache_write_tokens: u64,
    /// What it cost as the app writes costs (`$0.042`, `$0.042+?`);
    /// `None` when no call had a price
    pub cost: Option<String>,
    /// When the session started, in Unix milliseconds, when known
    pub started_ms: Option<u64>,
}

/// One line of the facts block.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemberFact {
    /// What it is (`Tokens`), drawn muted; none on a placeholder line
    pub label: Option<&'static str>,
    /// What it says
    pub value: String,
    /// Whether the value is a placeholder, drawn muted
    pub muted: bool,
}

impl MemberFact {
    fn new(label: &'static str, value: String) -> Self {
        Self {
            label: Some(label),
            value,
            muted: false,
        }
    }

    fn placeholder(value: &str) -> Self {
        Self {
            label: None,
            value: value.to_owned(),
            muted: true,
        }
    }
}

/// Columns a fact's label takes, its gap to the value included: the
/// longest label, `Session`, and two blanks.
pub const FACT_LABEL_COLUMNS: usize = 9;

/// What the card says in place of its usage before a model call.
pub const NO_CALLS: &str = "No model calls yet";

/// What the card says for the cost when no call had a price.
pub const NOT_PRICED: &str = "Not priced";

/// What the card says when neither its repo nor its branch is known.
pub const NO_WORKSPACE: &str = "No repo or branch";

impl MemberCard {
    /// The facts block, in the order drawn, as of `now_ms` (Unix
    /// milliseconds) for how long the session has run.
    #[must_use]
    pub fn facts(&self, now_ms: u64) -> Vec<MemberFact> {
        let mut facts = match &self.usage {
            Some(usage) => usage_facts(usage, now_ms),
            None => vec![MemberFact::placeholder(NO_CALLS)],
        };
        facts.extend(
            (self.machine.as_ref())
                .map(|machine| MemberFact::new("Machine", machine_value(machine, self.asleep))),
        );
        facts.extend(workspace_facts(self.workspace.as_ref()));
        facts
    }
}

/// Model, Tokens, Cache, Cost and Session of `usage`.
fn usage_facts(usage: &MemberUsage, now_ms: u64) -> Vec<MemberFact> {
    let mut facts = Vec::with_capacity(5);
    if !usage.models.is_empty() {
        let label = if usage.models.len() == 1 {
            "Model"
        } else {
            "Models"
        };
        facts.push(MemberFact::new(label, usage.models.join(", ")));
    }
    let tokens = format!(
        "{} in · {} out",
        format_tokens(usage.input_tokens),
        format_tokens(usage.output_tokens)
    );
    facts.push(MemberFact::new("Tokens", tokens));
    let cache = format!(
        "{} read · {} write",
        format_tokens(usage.cache_read_tokens),
        format_tokens(usage.cache_write_tokens)
    );
    facts.push(MemberFact::new("Cache", cache));
    facts.push(match &usage.cost {
        Some(cost) => MemberFact::new("Cost", cost.clone()),
        None => MemberFact {
            muted: true,
            ..MemberFact::new("Cost", NOT_PRICED.to_owned())
        },
    });
    if let Some(started_ms) = usage.started_ms {
        let seconds = now_ms.saturating_sub(started_ms) / 1000;
        facts.push(MemberFact::new("Session", format_duration(seconds)));
    }
    facts
}

/// `€0.4210 · €0.0510/h` while it runs, `€0.4210 · asleep` while it
/// sleeps, else the total alone.
fn machine_value(machine: &MachineCostView, asleep: bool) -> String {
    match (&machine.per_hour, asleep) {
        (_, true) => format!("{} · asleep", machine.total),
        (Some(per_hour), false) => format!("{} · {per_hour}", machine.total),
        (None, false) => machine.total.clone(),
    }
}

/// Repo and Branch of `workspace`, each when known; [`NO_WORKSPACE`]
/// when neither is.
fn workspace_facts(workspace: Option<&WorkspaceView>) -> Vec<MemberFact> {
    let known = |value: Option<&String>| {
        value
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let repo = workspace.and_then(|workspace| known(workspace.repo.as_ref()));
    let branch = workspace.and_then(|workspace| known(workspace.branch.as_ref()));
    if repo.is_none() && branch.is_none() {
        return vec![MemberFact::placeholder(NO_WORKSPACE)];
    }
    let repo = repo.map(|repo| MemberFact::new("Repo", repo));
    let branch = branch.map(|branch| MemberFact::new("Branch", branch));
    repo.into_iter().chain(branch).collect()
}
