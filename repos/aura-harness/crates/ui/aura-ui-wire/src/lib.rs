//! # aura-ui-wire
//!
//! Layer: ui
//!
//! The UI protocol over a network (`docs/aura-in-the-cloud.md` section 6
//! and P5): what a desktop, phone or web client and a hub say to each
//! other over one WebSocket, as JSON frames.
//!
//! - A client opens with [`ClientFrame::Hello`]: the wire version it
//!   speaks, its zID access token, its name, whether it wants to drive and
//!   the last command it saw. The hub answers [`HubFrame::Welcome`] or
//!   [`HubFrame::Refused`], then streams [`HubFrame::Command`]s, each with
//!   its sequence number, replaying what the client missed first.
//! - A driving client sends [`ClientFrame::Event`]s; a new token every
//!   time it refreshes one ([`ClientFrame::Token`]).
//!
//! ## Invariants
//!
//! - A frame is at most [`MAX_FRAME`] bytes, both ways; a larger one is
//!   refused before it is parsed or sent.
//! - Versions are checked first: a client and a hub on different
//!   [`WIRE_VERSION`]s refuse each other, saying which side to update.
//! - [`Replay`] keeps at most [`REPLAY`] commands; a client further behind
//!   gets the whole ring and is told so ([`Missed::FromStart`]).
//! - Local-only commands and events (`aura-ui`'s `#[serde(skip)]`
//!   variants: a live shell, a revealed secret, a typed password) fail to
//!   encode and are never sent.
//! - Events that would start a process on the hub (a typed command, a
//!   chat's live shell) are left out of the wire ([`refused_on_hub`]):
//!   [`ClientFrame::Event`] neither encodes nor decodes them.

use std::collections::VecDeque;

use aura_ui::{UiCommand, UiEvent};
use serde::{Deserialize, Serialize};

mod refused;

pub use refused::refused_on_hub;

/// The wire version this build speaks.
pub const WIRE_VERSION: u32 = 1;
/// Largest frame either side sends or takes.
pub const MAX_FRAME: usize = 1024 * 1024;
/// Commands a hub keeps for clients that reconnect.
pub const REPLAY: usize = 4096;
/// The route a hub serves the wire on.
pub const WIRE_PATH: &str = "/v1/hub/wire";

/// What a client says. `Event` is the common frame, so it isn't boxed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ClientFrame {
    /// The first frame: who it is and what it wants.
    Hello {
        /// The wire version it speaks
        wire: u32,
        /// Its zID access token
        token: String,
        /// Its name, as other clients see it (`AURA on laptop`)
        client: String,
        /// Whether it wants to drive (send events); one client drives at a
        /// time, and a new driver takes over
        drive: bool,
        /// The last command it saw, when it reconnects
        #[serde(default)]
        last_seq: Option<u64>,
    },
    /// A refreshed zID access token.
    Token {
        /// The token
        token: String,
    },
    /// What the user did, from the driving client.
    Event {
        /// The event; never one [`refused_on_hub`]
        #[serde(with = "refused::hub_event")]
        event: UiEvent,
    },
    /// Are you there?
    Ping,
}

/// Which side should update when versions differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    /// The client is older than the hub
    Client,
    /// The hub is older than the client
    Hub,
}

/// What a hub says. `Command` is the one sent all the time, so it isn't
/// boxed for the rarer, smaller frames' sake.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum HubFrame {
    /// The client is in.
    Welcome {
        /// The wire version the hub speaks
        wire: u32,
        /// Whether this client drives
        driver: bool,
        /// Whether what follows starts from the beginning of the ring
        /// rather than right after the client's `last_seq`
        from_start: bool,
    },
    /// The client isn't let in, and why.
    Refused {
        /// Why, as shown to the user
        reason: String,
        /// Which side to update, when the versions differ
        #[serde(default, skip_serializing_if = "Option::is_none")]
        update: Option<Update>,
    },
    /// A command for the UI.
    Command {
        /// Its place in the hub's stream
        seq: u64,
        /// The command
        command: UiCommand,
    },
    /// Another client took over driving, or the token lapsed: this one
    /// stops (a driver stays attached read-only after a takeover).
    Detached {
        /// Why, as shown to the user
        reason: String,
    },
    /// Yes.
    Pong,
}

/// Why a frame couldn't be encoded or decoded.
#[derive(Debug, thiserror::Error)]
pub enum WireError {
    /// It is over [`MAX_FRAME`].
    #[error("a frame of {0} bytes is over the wire's {MAX_FRAME}")]
    TooLarge(usize),
    /// It isn't a frame (or carries a local-only variant).
    #[error("not a frame: {0}")]
    Json(#[from] serde_json::Error),
}

/// `frame` as the text sent.
///
/// # Errors
/// [`WireError`] when it is too large or local-only.
pub fn encode<T: Serialize>(frame: &T) -> Result<String, WireError> {
    let text = serde_json::to_string(frame)?;
    if text.len() > MAX_FRAME {
        return Err(WireError::TooLarge(text.len()));
    }
    Ok(text)
}

/// The frame in `text`.
///
/// # Errors
/// [`WireError`] when it is too large or isn't one.
pub fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, WireError> {
    if text.len() > MAX_FRAME {
        return Err(WireError::TooLarge(text.len()));
    }
    Ok(serde_json::from_str(text)?)
}

/// Whether a client speaking `client` may talk to a hub speaking `hub`;
/// the refusal when not.
#[must_use]
pub fn refusal(client: u32, hub: u32) -> Option<HubFrame> {
    let (update, older) = match client.cmp(&hub) {
        std::cmp::Ordering::Equal => return None,
        std::cmp::Ordering::Less => (Update::Client, "this app"),
        std::cmp::Ordering::Greater => (Update::Hub, "your hub"),
    };
    Some(HubFrame::Refused {
        reason: format!(
            "{older} is older than the other side (wire {client} here, {hub} on the hub): update {older}"
        ),
        update: Some(update),
    })
}

/// What a reconnecting client missed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missed {
    /// The commands after its `last_seq`, all still in the ring
    After(Vec<(u64, String)>),
    /// It is further behind than the ring goes: the whole ring
    FromStart(Vec<(u64, String)>),
}

/// The hub's last [`REPLAY`] commands, already encoded, by sequence.
#[derive(Debug, Default)]
pub struct Replay {
    ring: VecDeque<(u64, String)>,
    next: u64,
    capacity: usize,
}

impl Replay {
    /// A ring of [`REPLAY`] commands.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(REPLAY)
    }

    /// A ring of `capacity` commands (tests).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            ring: VecDeque::with_capacity(capacity.min(REPLAY)),
            next: 1,
            capacity: capacity.max(1),
        }
    }

    /// Keep `command`, encoded as a [`HubFrame::Command`]; its sequence
    /// number and frame, or `None` for a local-only command (dropped).
    pub fn push(&mut self, command: UiCommand) -> Option<(u64, String)> {
        let seq = self.next;
        let frame = encode(&HubFrame::Command { seq, command }).ok()?;
        self.next += 1;
        if self.ring.len() == self.capacity {
            self.ring.pop_front();
        }
        self.ring.push_back((seq, frame.clone()));
        Some((seq, frame))
    }

    /// What a client whose last command was `last_seq` (none: a first
    /// attach) missed.
    #[must_use]
    pub fn missed(&self, last_seq: Option<u64>) -> Missed {
        let oldest = self.ring.front().map_or(self.next, |(seq, _)| *seq);
        match last_seq {
            Some(seen) if seen.saturating_add(1) >= oldest => Missed::After(
                self.ring
                    .iter()
                    .filter(|(seq, _)| *seq > seen)
                    .cloned()
                    .collect(),
            ),
            _ => Missed::FromStart(self.ring.iter().cloned().collect()),
        }
    }
}

#[cfg(test)]
mod tests;
