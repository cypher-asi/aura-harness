//! Agent codes in the chat's text as links: which codes there are, where
//! they fall in a line of text, and opening the agent of one clicked.
//!
//! A code is only a link when it names an agent the user can open: one
//! the registry lists (subagents too), one in the archive, or a member or
//! coordinator of a listed channel. A code two agents share is no link,
//! so a click never opens the wrong one. Everything else that looks like
//! a code (`HTTP2`, `ABC123`) stays plain.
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

/// The agent id an `aura-agent:` link goes to, if `url` is one.
pub(crate) fn agent_link_id(url: &str) -> Option<&str> {
    url.strip_prefix(AGENT_LINK_SCHEME)
        .filter(|id| !id.is_empty())
}

/// The codes the chat makes links of, each with the agent it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AgentCodes {
    /// Agent id by code, codes in upper case
    ids: HashMap<String, String>,
    /// A hash of `ids`, which changes only when they do
    fingerprint: u64,
}

impl AgentCodes {
    /// The codes of `agents`, less any two of them share.
    pub(crate) fn of<'a>(agents: impl IntoIterator<Item = &'a AgentSummary>) -> Self {
        let mut found: BTreeMap<String, Option<String>> = BTreeMap::new();
        for agent in agents {
            let Some(code) = agent.code.as_deref().filter(|code| is_code(code)) else {
                continue;
            };
            found
                .entry(code.to_string())
                .and_modify(|id| {
                    if id.as_deref() != Some(agent.id.as_str()) {
                        *id = None;
                    }
                })
                .or_insert_with(|| Some(agent.id.clone()));
        }
        let mut hasher = DefaultHasher::new();
        let ids: HashMap<String, String> = found
            .into_iter()
            .filter_map(|(code, id)| Some((code, id?)))
            .inspect(|pair| pair.hash(&mut hasher))
            .collect();
        Self {
            fingerprint: hasher.finish(),
            ids,
        }
    }

    /// A hash of the codes and their agents: equal tables, equal hashes.
    pub(crate) const fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Whether there are no codes.
    pub(crate) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The id of the agent `code` opens.
    pub(crate) fn id_of(&self, code: &str) -> Option<&str> {
        self.ids.get(code).map(String::as_str)
    }

    /// The known codes in `text`, `@` included where it is written, each
    /// with its agent's id, in order.
    pub(crate) fn find_in<'a>(&'a self, text: &str) -> Vec<(Range<usize>, &'a str)> {
        if self.is_empty() || !has_letter_then_digit(text) {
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

/// Whether `code` reads as an agent code: capitals, then digits.
fn is_code(code: &str) -> bool {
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
    /// the archive and the listed channels' members. The chat lays itself
    /// out again only when they changed (see [`AgentCodes::fingerprint`]).
    pub(crate) fn refresh_agent_codes(&mut self) {
        let channel_members = self
            .channels()
            .iter()
            .flat_map(|channel| channel.members.iter());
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
            .chain(self.channels().iter().flat_map(|c| c.members.iter()))
            .find(|agent| agent.id == agent_id)
    }

    /// Open the chat of `agent_id`, whose code was clicked in the chat:
    /// as the TASKS tab's rows open their agent. One the app no longer
    /// knows says so.
    pub(crate) fn open_agent_link(&mut self, agent_id: &str) {
        let Some(agent) = self.known_agent(agent_id) else {
            self.notifications.current = Some((
                "That agent is no longer here".to_string(),
                NotificationType::Warning,
            ));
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
            .chain(self.channels().iter().flat_map(|c| c.members.iter()))
            .filter(|agent| agent.name == label)
            .map(|agent| agent.id.as_str());
        let first = named.next()?;
        named.all(|id| id == first).then(|| first.to_string())
    }

    /// What the tooltip of `agent_id`'s code says: its code, its kind and
    /// what it is doing now. `None` for an agent the app doesn't know.
    pub(crate) fn agent_link_label(&self, agent_id: &str) -> Option<String> {
        let agent = self.known_agent(agent_id)?;
        let code = agent.code.as_deref().unwrap_or(&agent.name);
        let kind = agent.definition.as_deref().unwrap_or(&agent.name);
        let archived = self.archived.items.iter().any(|a| a.id == agent.id);
        Some(format!(
            "{code} · {kind} · {}",
            agent_status(agent, archived)
        ))
    }
}

/// What `agent` is doing, in a word or two, for its code's tooltip.
fn agent_status(agent: &AgentSummary, archived: bool) -> &'static str {
    if agent.error.is_some() {
        "failed"
    } else if agent.waiting_for_sign_in {
        "waiting for sign-in"
    } else if agent.starting {
        "starting"
    } else if agent.reconnecting {
        "reconnecting"
    } else if agent.waiting {
        "waiting for its machine"
    } else if agent.running {
        "working"
    } else if archived {
        "archived"
    } else {
        "idle"
    }
}

#[cfg(test)]
mod tests;
