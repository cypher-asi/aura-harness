//! Agent codes and names in the chat's text as links: which there are,
//! where they fall in a line of text, and opening the agent of one
//! clicked.
//!
//! A code is only a link when it names an agent the user can open: one
//! the registry lists (subagents too), one in the archive, or a member or
//! coordinator of a listed channel. A code two agents share is no link,
//! so a click never opens the wrong one. Everything else that looks like
//! a code (`HTTP2`, `ABC123`) stays plain.
//!
//! An agent's name is a link too when it could not be an ordinary word:
//! it has a digit in it (`rust-engineer #401`; see [`names`]). A name two
//! agents share is no link either.
//!
//! A code's link goes to `aura-agent:<id>`, which never reaches the
//! system's opener: [`App::open_link_at`] sends it to the agent instead.

use super::{App, NotificationType};
use crate::events::AgentSummary;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

/// Where an agent code's link goes, before the agent's id.
pub(crate) const AGENT_LINK_SCHEME: &str = "aura-agent:";

/// The link that opens agent `id`.
pub(crate) fn agent_link_url(id: &str) -> Arc<str> {
    Arc::from(format!("{AGENT_LINK_SCHEME}{id}"))
}

/// What a channel post's header puts after its author when it answers
/// another post (`RE36 ↩`).
const REPLY_MARK: &str = " ↩";

/// The agent id an `aura-agent:` link goes to, if `url` is one.
pub fn agent_link_id(url: &str) -> Option<&str> {
    url.strip_prefix(AGENT_LINK_SCHEME)
        .filter(|id| !id.is_empty())
}

/// The codes and names the chat makes links of, each with the agent it
/// opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AgentCodes {
    /// Agent id by code, codes in upper case
    ids: HashMap<String, String>,
    /// Agent id by distinctive name, longest names first
    names: Vec<(String, String)>,
    /// Agent id by any code or name, for the label of a message header,
    /// which always names an agent or the user
    senders: HashMap<String, String>,
    /// A hash of `ids`, `names` and `senders`, which changes only when
    /// they do
    fingerprint: u64,
}

impl AgentCodes {
    /// The codes and distinctive names of `agents`, less any two of them
    /// share.
    pub(crate) fn of<'a>(agents: impl IntoIterator<Item = &'a AgentSummary>) -> Self {
        let mut codes: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut senders: BTreeMap<String, Option<String>> = BTreeMap::new();
        for agent in agents {
            let labels = [agent.code.as_deref(), Some(agent.name.as_str())];
            for label in labels.into_iter().flatten().map(str::trim) {
                if !label.is_empty() {
                    claim(&mut senders, label, &agent.id);
                }
            }
            if let Some(code) = agent.code.as_deref().filter(|code| is_code(code)) {
                claim(&mut codes, code, &agent.id);
            }
            if names::is_distinctive(&agent.name) && !is_code(&agent.name) {
                claim(&mut names, &agent.name, &agent.id);
            }
        }
        let mut hasher = DefaultHasher::new();
        let ids: HashMap<String, String> = unshared(codes)
            .inspect(|pair| pair.hash(&mut hasher))
            .collect();
        let mut names: Vec<(String, String)> = unshared(names)
            .inspect(|pair| pair.hash(&mut hasher))
            .collect();
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let senders: HashMap<String, String> = unshared(senders)
            .inspect(|pair| pair.hash(&mut hasher))
            .collect();
        Self {
            fingerprint: hasher.finish(),
            ids,
            names,
            senders,
        }
    }

    /// A hash of the codes and their agents: equal tables, equal hashes.
    pub(crate) const fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Whether there are no codes and no names.
    pub(crate) fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.names.is_empty()
    }

    /// The id of the agent `code` opens.
    pub(crate) fn id_of(&self, code: &str) -> Option<&str> {
        self.ids.get(code).map(String::as_str)
    }

    /// The id of the agent a message header's label names: its code, a
    /// reply's `↩` and an `@` left out, else a code or name only that
    /// agent has. Unlike prose, any name will do, a header naming no one
    /// else. `None` for a label no one agent has, such as the user's.
    pub(crate) fn sender_id(&self, label: &str) -> Option<&str> {
        let label = label.trim();
        let label = label.strip_suffix(REPLY_MARK).unwrap_or(label).trim();
        let label = label.strip_prefix('@').unwrap_or(label);
        if label.is_empty() {
            return None;
        }
        self.id_of(label)
            .or_else(|| self.senders.get(label).map(String::as_str))
    }

    /// The known codes and names in `text`, a code's `@` included where it
    /// is written, each with its agent's id, in order. Where two overlap
    /// the longer is kept.
    pub(crate) fn find_in<'a>(&'a self, text: &str) -> Vec<(Range<usize>, &'a str)> {
        let mut found = self.codes_in(text);
        if !found.is_empty() || text.bytes().any(|b| b.is_ascii_digit()) {
            found.extend(names::names_in(&self.names, text));
        }
        names::longest_first(found)
    }

    /// The known codes in `text`, in order.
    fn codes_in<'a>(&'a self, text: &str) -> Vec<(Range<usize>, &'a str)> {
        if self.ids.is_empty() || !has_letter_then_digit(text) {
            return Vec::new();
        }
        let bytes = text.as_bytes();
        let mut found = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            // Codes are ASCII: a token only starts on a char boundary.
            if !text.is_char_boundary(i) {
                i += 1;
                continue;
            }
            let Some((start, code, end)) = token_at(text, i) else {
                i += 1;
                continue;
            };
            if let Some(id) = self.id_of(code) {
                found.push((start..end, id));
            }
            i = end;
        }
        found
    }
}

/// Record that `key` (a code or a name) is `id`'s, or no one's when
/// another agent has it too.
fn claim(found: &mut BTreeMap<String, Option<String>>, key: &str, id: &str) {
    found
        .entry(key.to_string())
        .and_modify(|held| {
            if held.as_deref() != Some(id) {
                *held = None;
            }
        })
        .or_insert_with(|| Some(id.to_string()));
}

/// The keys of `found` exactly one agent has, with that agent.
fn unshared(found: BTreeMap<String, Option<String>>) -> impl Iterator<Item = (String, String)> {
    found.into_iter().filter_map(|(key, id)| Some((key, id?)))
}

/// Whether `code` reads as an agent code: capitals, then digits.
pub(crate) fn is_code(code: &str) -> bool {
    let letters = code.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = code[letters..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    letters > 0 && digits > 0 && letters + digits == code.len()
}

/// Whether `text` has a capital right before a digit anywhere, which any
/// code does; most text has none, and is passed over at once.
fn has_letter_then_digit(text: &str) -> bool {
    text.as_bytes()
        .windows(2)
        .any(|pair| pair[0].is_ascii_uppercase() && pair[1].is_ascii_digit())
}

/// The code token starting at byte `i` of `text`: an optional `@`, then
/// capitals and digits, standing apart from the words around it. Returns
/// where the token starts and ends and the code without its `@`.
fn token_at(text: &str, i: usize) -> Option<(usize, &str, usize)> {
    let bytes = text.as_bytes();
    let before = text[..i].chars().next_back();
    if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.' | '@')) {
        return None;
    }
    let at = usize::from(bytes.get(i) == Some(&b'@'));
    let code_start = i + at;
    let letters = bytes[code_start..]
        .iter()
        .take_while(|b| b.is_ascii_uppercase())
        .count();
    let digits = bytes[code_start + letters..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if letters == 0 || digits == 0 {
        return None;
    }
    let end = code_start + letters + digits;
    let after = text[end..].chars().next();
    if after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some((i, &text[code_start..end], end))
}

impl App {
    /// Rebuild the codes the chat makes links of, from the listed agents,
    /// the archive and the listed channels' members (not their system
    /// members, which have no chat to open). The chat lays itself out
    /// again only when they changed (see [`AgentCodes::fingerprint`]).
    pub(crate) fn refresh_agent_codes(&mut self) {
        let channel_members = self.channel_agents();
        let codes = AgentCodes::of(
            self.agents
                .iter()
                .chain(&self.archived.items)
                .chain(channel_members),
        );
        if codes != *self.chat.agent_codes {
            self.chat.agent_codes = Arc::new(codes);
        }
    }

    /// The codes the chat makes links of, shared with its line cache.
    pub(crate) fn agent_codes(&self) -> &Arc<AgentCodes> {
        &self.chat.agent_codes
    }

    /// The agent `agent_id`, wherever the app has it: listed, archived or
    /// a channel's member.
    pub(crate) fn known_agent(&self, agent_id: &str) -> Option<&AgentSummary> {
        self.agents
            .iter()
            .chain(&self.archived.items)
            .chain(self.channel_agents())
            .find(|agent| agent.id == agent_id)
    }

    /// The listed channels' members but their system members.
    fn channel_agents(&self) -> impl Iterator<Item = &AgentSummary> {
        self.channels()
            .iter()
            .flat_map(|channel| channel.members.iter())
            .filter(|member| member.system.is_none())
    }

    /// Open the chat of `agent_id`, whose code was clicked in the chat:
    /// as the TASKS tab's rows open their agent. One the app no longer
    /// knows says so.
    pub(crate) fn open_agent_link(&mut self, agent_id: &str) {
        let Some(agent) = self.known_agent(agent_id) else {
            self.notifications.show(Some((
                "That agent is no longer here".to_string(),
                NotificationType::Warning,
            )));
            return;
        };
        let name = agent.code.clone().unwrap_or_else(|| agent.name.clone());
        let id = agent.id.clone();
        self.open_assigned_agent(&id, &name);
    }

    /// The agent a label naming one opens, by id: its code, as a chat code
    /// links (a code two agents share opens nothing), or else the name of
    /// exactly one agent the app knows. `None` for one that can't be
    /// opened: unknown, another user's, or a name two agents share.
    pub(crate) fn agent_link_target(&self, label: &str) -> Option<String> {
        let label = label.trim().trim_start_matches('@');
        if label.is_empty() {
            return None;
        }
        if let Some(id) = self.agent_codes().id_of(label) {
            return Some(id.to_string());
        }
        let mut named = self
            .agents
            .iter()
            .chain(&self.archived.items)
            .chain(self.channel_agents())
            .filter(|agent| agent.name == label)
            .map(|agent| agent.id.as_str());
        let first = named.next()?;
        named.all(|id| id == first).then(|| first.to_string())
    }
}

mod names;

#[cfg(test)]
mod tests;
