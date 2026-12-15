//! [`PreviewBoard`]: the links published on one host, with the rules
//! every keeper shares. Pure: callers probe ports and hand the answers in.
//!
//! ## Invariants
//!
//! - A label names at most one link on the board; only the agent that
//!   published it may move or remove it.
//! - A port is published under at most one label.
//! - An agent holds at most [`BoardLimits::per_agent`] links and the
//!   board at most [`BoardLimits::total`].
//! - A link whose port missed [`MISSES_TO_DROP`] sweeps in a row is
//!   dropped; one answer resets its count, so a dev server may restart.

use std::collections::{BTreeMap, BTreeSet};

use aura_core_types::preview::{check_port, PreviewError, PreviewLabel};
use aura_core_types::AgentId;

/// Sweeps in a row a port may miss before its link goes.
pub const MISSES_TO_DROP: u8 = 3;

/// Most links an agent may hold on one host.
pub const MAX_LINKS_PER_AGENT: usize = 5;

/// How many links a board holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardLimits {
    /// Per agent.
    pub per_agent: usize,
    /// On the whole board.
    pub total: usize,
}

impl BoardLimits {
    /// One cloud machine: its agents share [`MAX_LINKS_PER_AGENT`].
    pub const MACHINE: Self = Self {
        per_agent: MAX_LINKS_PER_AGENT,
        total: MAX_LINKS_PER_AGENT,
    };
    /// This computer: every local agent has its own allowance.
    pub const LOCAL: Self = Self {
        per_agent: MAX_LINKS_PER_AGENT,
        total: 64,
    };
}

/// One published port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardEntry {
    /// Its label.
    pub label: PreviewLabel,
    /// The port on the host.
    pub port: u16,
    /// The agent that published it.
    pub agent: AgentId,
    misses: u8,
}

/// What a publish did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    /// A new link.
    New,
    /// The label's link now reaches another port.
    Moved {
        /// The port it reached before.
        from: u16,
    },
    /// The link was already there.
    Unchanged,
}

/// Why the board refused a change.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoardError {
    /// A bad label or port.
    #[error(transparent)]
    Invalid(#[from] PreviewError),
    /// Another agent holds the label.
    #[error("label `{label}` is another agent's link; pick another label")]
    Taken {
        /// The label.
        label: PreviewLabel,
    },
    /// The port is published under another label.
    #[error("port {port} is already published as `{label}`")]
    PortShared {
        /// The port.
        port: u16,
        /// Its label.
        label: PreviewLabel,
    },
    /// The port belongs to the host itself.
    #[error("port {0} is the host's own and can't be published")]
    Reserved(u16),
    /// No room left.
    #[error("at most {limit} links at once {scope}; unpublish one first")]
    Full {
        /// The limit hit.
        limit: usize,
        /// `per agent` or `on this machine`.
        scope: &'static str,
    },
    /// Nothing of the caller's has the label.
    #[error("you have no link labelled `{0}`")]
    NotPublished(PreviewLabel),
}

/// The links on one host.
#[derive(Debug)]
pub struct PreviewBoard {
    entries: BTreeMap<PreviewLabel, BoardEntry>,
    reserved: BTreeSet<u16>,
    limits: BoardLimits,
}

impl PreviewBoard {
    /// An empty board holding at most `limits`.
    #[must_use]
    pub fn new(limits: BoardLimits) -> Self {
        Self {
            entries: BTreeMap::new(),
            reserved: BTreeSet::new(),
            limits,
        }
    }

    /// Refuse `port` from now on: the host's own (a node, a gate).
    pub fn reserve(&mut self, port: u16) {
        self.reserved.insert(port);
    }

    /// Stop refusing `port`.
    pub fn release(&mut self, port: u16) {
        self.reserved.remove(&port);
    }

    /// Publish `port` as `label` for `agent`. The caller has checked that
    /// the port answers.
    ///
    /// # Errors
    ///
    /// [`BoardError`] saying which rule refused it.
    pub fn publish(
        &mut self,
        agent: AgentId,
        label: PreviewLabel,
        port: u16,
    ) -> Result<Published, BoardError> {
        check_port(port)?;
        if self.reserved.contains(&port) {
            return Err(BoardError::Reserved(port));
        }
        if let Some(other) = self
            .entries
            .values()
            .find(|entry| entry.port == port && entry.label != label)
        {
            return Err(BoardError::PortShared {
                port,
                label: other.label.clone(),
            });
        }
        if let Some(entry) = self.entries.get_mut(&label) {
            if entry.agent != agent {
                return Err(BoardError::Taken { label });
            }
            let from = std::mem::replace(&mut entry.port, port);
            entry.misses = 0;
            return Ok(if from == port {
                Published::Unchanged
            } else {
                Published::Moved { from }
            });
        }
        self.check_room(agent)?;
        let entry = BoardEntry {
            label: label.clone(),
            port,
            agent,
            misses: 0,
        };
        self.entries.insert(label, entry);
        Ok(Published::New)
    }

    fn check_room(&self, agent: AgentId) -> Result<(), BoardError> {
        let own = self.entries.values().filter(|e| e.agent == agent).count();
        if own >= self.limits.per_agent {
            return Err(BoardError::Full {
                limit: self.limits.per_agent,
                scope: "per agent",
            });
        }
        if self.entries.len() >= self.limits.total {
            return Err(BoardError::Full {
                limit: self.limits.total,
                scope: "on this machine",
            });
        }
        Ok(())
    }

    /// Remove `agent`'s link `label`.
    ///
    /// # Errors
    ///
    /// [`BoardError::NotPublished`] when `agent` has no such link.
    pub fn unpublish(
        &mut self,
        agent: AgentId,
        label: &PreviewLabel,
    ) -> Result<BoardEntry, BoardError> {
        match self.entries.get(label) {
            Some(entry) if entry.agent == agent => {}
            _ => return Err(BoardError::NotPublished(label.clone())),
        }
        self.entries
            .remove(label)
            .ok_or_else(|| BoardError::NotPublished(label.clone()))
    }

    /// Every link, by label.
    pub fn entries(&self) -> impl Iterator<Item = &BoardEntry> {
        self.entries.values()
    }

    /// `agent`'s links, by label.
    #[must_use]
    pub fn of(&self, agent: AgentId) -> Vec<BoardEntry> {
        self.entries
            .values()
            .filter(|entry| entry.agent == agent)
            .cloned()
            .collect()
    }

    /// The link labelled `label`.
    #[must_use]
    pub fn get(&self, label: &PreviewLabel) -> Option<&BoardEntry> {
        self.entries.get(label)
    }

    /// The ports a sweep probes.
    #[must_use]
    pub fn ports(&self) -> Vec<u16> {
        self.entries.values().map(|entry| entry.port).collect()
    }

    /// Count a miss for each link whose port `answers` says is closed and
    /// drop those at [`MISSES_TO_DROP`]; returns the links dropped.
    pub fn sweep(&mut self, answers: &dyn Fn(u16) -> bool) -> Vec<BoardEntry> {
        let mut dropped = Vec::new();
        self.entries.retain(|_, entry| {
            if answers(entry.port) {
                entry.misses = 0;
                return true;
            }
            entry.misses += 1;
            if entry.misses < MISSES_TO_DROP {
                return true;
            }
            dropped.push(entry.clone());
            false
        });
        dropped
    }
}
