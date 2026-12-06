//! Who pushed a QUEUE entry, by the code the rest of the app shows that
//! agent by (`RUS515`, not `rust-engineer #515`): the entry's row, its
//! detail, its modal and its menu all ask [`App::queue_owner`], so they
//! never disagree with each other or with MEMBERS and the chat.
//!
//! An entry names its agent by a label: its code, or for entries queued
//! before the hub recorded codes, its name. The label is read in turn as:
//!
//! 1. an agent the app knows (listed, archived, a channel's member or
//!    archived member): that agent's own code;
//! 2. a code already (`RUS515`);
//! 3. a permanent agent's instance, `<definition> #<n>`: the roster's
//!    abbreviation of the definition and `n` (`engineer #30` is `ENG30`);
//! 4. the code the entry's branch ends with (`aura/<task>-rus515`), when
//!    its number is the label's, or the label has none;
//! 5. the label as given.
//!
//! The registry's rules for making a prefix are not repeated here: only
//! the agents' stored codes and the roster's abbreviations are trusted,
//! so an old registry's prefixes come out as it gave them.

use crate::app::agent_links::is_code;
use crate::app::App;
use crate::events::{AgentSummary, MergeEntryView};

/// The prefix of the branches aura's agents push.
const AGENT_BRANCH_PREFIX: &str = "aura/";

/// The agent that pushed a QUEUE entry, as the queue shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueueOwner {
    /// What the queue shows: its code, else its label as given; never
    /// empty
    pub code: String,
    /// The agent a click on it opens, when the app can open it
    pub agent_id: Option<String>,
}

impl App {
    /// Who pushed `entry`, by code; `None` only when the entry names no
    /// agent and its branch ends in no code.
    #[must_use]
    pub(crate) fn queue_owner(&self, entry: &MergeEntryView) -> Option<QueueOwner> {
        let label = entry.agent.as_deref().map_or("", str::trim);
        let openable = (!label.is_empty())
            .then(|| self.agent_link_target(label))
            .flatten();
        let known = (openable.as_deref())
            .and_then(|id| self.known_agent(id))
            .or_else(|| self.archived_member_labelled(label));
        if let Some(code) = known.and_then(own_code) {
            return Some(QueueOwner {
                code: code.to_string(),
                agent_id: openable,
            });
        }
        let abbreviation_of =
            |definition: &str| self.definition_abbreviation(definition).map(str::to_string);
        let code = owner_code(label, &entry.branch, &abbreviation_of)?;
        let agent_id = openable.or_else(|| self.agent_codes().id_of(&code).map(str::to_string));
        Some(QueueOwner { code, agent_id })
    }

    /// The archived member of a listed channel `label` names, by name or
    /// code: the agents the chat's links leave out.
    fn archived_member_labelled(&self, label: &str) -> Option<&AgentSummary> {
        if label.is_empty() {
            return None;
        }
        (self.channels().iter())
            .flat_map(|channel| &channel.archived_members)
            .find(|member| {
                member.name.trim() == label || member.code.as_deref().map(str::trim) == Some(label)
            })
    }

    /// The roster's abbreviation of the permanent agent `definition`
    /// (`RUS` for `rust-engineer`), as MEMBERS uses it.
    fn definition_abbreviation(&self, definition: &str) -> Option<&str> {
        (self.definitions().iter())
            .find(|known| known.name == definition)
            .and_then(|known| known.abbreviation.as_deref())
            .map(str::trim)
            .filter(|abbreviation| !abbreviation.is_empty())
    }
}

/// `agent`'s own code, when it has one.
fn own_code(agent: &AgentSummary) -> Option<&str> {
    agent
        .code
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty())
}

/// The code an entry labelled `label` on `branch` is shown by, when no
/// agent the app knows has it (steps 2 to 5 of the module's list).
/// `abbreviation_of` gives a permanent agent's abbreviation by its name.
/// `None` only for an empty label on a branch without a code.
fn owner_code(
    label: &str,
    branch: &str,
    abbreviation_of: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let label = label.trim();
    if is_code(label) {
        return Some(label.to_string());
    }
    if let Some(code) = instance_code(label, abbreviation_of) {
        return Some(code);
    }
    let from_branch = branch_code(branch).filter(|code| numbers_agree(label, code));
    from_branch.or_else(|| (!label.is_empty()).then(|| label.to_string()))
}

/// The code of the instance `<definition> #<n>`, when the roster has the
/// definition's abbreviation.
fn instance_code(label: &str, abbreviation_of: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let (definition, number) = label.rsplit_once(" #")?;
    let number = positive_number(number)?;
    let abbreviation = abbreviation_of(definition.trim())?;
    Some(format!("{abbreviation}{number}"))
}

/// `text` as a positive number written without leading zeros.
fn positive_number(text: &str) -> Option<u64> {
    let canonical = !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|_| canonical)
}

/// The code an agent's branch ends with, in capitals: `aura/fix-rus12`
/// is `RUS12`.
fn branch_code(branch: &str) -> Option<String> {
    let rest = branch.trim().strip_prefix(AGENT_BRANCH_PREFIX)?;
    let (_, code) = rest.rsplit_once('-')?;
    let code = code.to_ascii_uppercase();
    is_code(&code).then_some(code)
}

/// Whether `code` could be the agent `label` names: the number `label`
/// ends with, when it has one, is `code`'s.
fn numbers_agree(label: &str, code: &str) -> bool {
    let Some(number) = trailing_number(label) else {
        return true;
    };
    trailing_number(code) == Some(number)
}

/// The number `text` ends with.
fn trailing_number(text: &str) -> Option<u64> {
    let rest = text.trim_end_matches(|c: char| c.is_ascii_digit());
    text.get(rest.len()..)?.parse().ok()
}

#[cfg(test)]
mod tests;
