//! [`Party`]: who stopped a cloud request.
//!
//! A request for a cloud machine passes this app, the Aura API, boxd and
//! the node on the machine, and a turn then reaches a model provider.
//! Every failure says which of them stopped it, so whoever reads the
//! first message knows where to look. A failure is never reported under
//! another party's name: that is what made one bad node build read as a
//! refused boxd sign-in.

use serde::{Deserialize, Serialize};

/// Who stopped a cloud request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Party {
    /// This app: the desktop hub, before or after it asked anyone.
    App,
    /// The Aura API, by a check or a record of its own.
    Api,
    /// boxd, which makes and runs the machines.
    Boxd,
    /// The Aura node on the machine.
    Node,
    /// The model provider, or the plan account a model call was signed
    /// with.
    Model,
    /// Not said: a failure from a build older than parties, or a party
    /// newer than this build. [`super::LaunchFailure::party`] then reads
    /// it from the code.
    #[default]
    #[serde(other)]
    Unknown,
}

impl Party {
    /// Every party a failure may name.
    pub const NAMED: [Self; 5] = [Self::App, Self::Api, Self::Boxd, Self::Node, Self::Model];

    /// The name on the wire and in logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Api => "api",
            Self::Boxd => "boxd",
            Self::Node => "node",
            Self::Model => "model",
            Self::Unknown => "unknown",
        }
    }

    /// Where a failure stopped, as its first words say it (`failed at
    /// boxd`); `None` when the party is not known.
    #[must_use]
    pub const fn place(self) -> Option<&'static str> {
        match self {
            Self::App => Some("in this app"),
            Self::Api => Some("at the Aura API"),
            Self::Boxd => Some("at boxd"),
            Self::Node => Some("on the node"),
            Self::Model => Some("at the model provider"),
            Self::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parties_have_wire_names_and_a_place_to_look() {
        for party in Party::NAMED {
            let json = serde_json::to_string(&party).unwrap();
            assert_eq!(json, format!("\"{}\"", party.as_str()));
            assert_eq!(serde_json::from_str::<Party>(&json).unwrap(), party);
            assert!(party.place().is_some(), "{party:?}");
        }
        let newer: Party = serde_json::from_str("\"satellite\"").unwrap();
        assert_eq!(newer, Party::Unknown);
        assert_eq!(Party::Unknown.place(), None);
    }
}
