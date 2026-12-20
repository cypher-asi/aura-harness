//! Where the agent that shipped a push ran when it shipped.
//!
//! It is recorded once, by the agent's own ship, and never read again
//! from where the agent is now: a member moves between this computer and
//! the cloud, and is archived, while its landed entries stay listed. An
//! entry queued before this was recorded, or found by a scan of the
//! remote (which learns of the push later), has none.

use serde::{Deserialize, Serialize};

/// Where an agent ran when it shipped a push.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShippedFrom {
    /// The hub's own computer
    Local,
    /// A cloud machine of the agent's own
    Cloud,
}

impl ShippedFrom {
    /// Where an agent ships from, given whether it runs on a cloud
    /// machine (`on_cloud_machine`) now.
    #[must_use]
    pub const fn of(on_cloud_machine: bool) -> Self {
        if on_cloud_machine {
            Self::Cloud
        } else {
            Self::Local
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Origin;

    #[test]
    fn an_origin_from_before_it_was_recorded_has_none_and_sends_none() {
        let old = r#"{"agent":"ab","agent_name":"RUS1","channel":"c1"}"#;
        let origin: Origin = serde_json::from_str(old).unwrap();
        assert_eq!(origin.shipped_from, None);
        let sent = serde_json::to_string(&origin).unwrap();
        assert!(!sent.contains("shipped_from"), "{sent}");
    }

    #[test]
    fn where_it_shipped_from_survives_a_round_trip() {
        for (on_cloud_machine, word) in [(true, "cloud"), (false, "local")] {
            let origin = Origin {
                shipped_from: Some(ShippedFrom::of(on_cloud_machine)),
                ..Origin::default()
            };
            let sent = serde_json::to_string(&origin).unwrap();
            assert!(
                sent.contains(&format!(r#""shipped_from":"{word}""#)),
                "{sent}"
            );
            let back: Origin = serde_json::from_str(&sent).unwrap();
            assert_eq!(back, origin);
        }
    }
}
