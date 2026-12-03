//! The fleet's system members: the parts of the app that keep the swarm
//! going without a model, listed in each channel's MEMBERS after its
//! agents so the whole fleet shows in one place. Each is defined here,
//! once, as an agent definition is in `agent_defs`; the app starts them
//! itself, and none can be assigned work, given a task or chatted with.

use serde::{Deserialize, Serialize};

/// Hex-id prefix of a system member's row; no agent id has a colon.
pub const SYSTEM_ID_PREFIX: &str = "system:";

/// One system member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemMember {
    /// Tests and lands the channel's merges, on its cloud runner or on
    /// this computer, and gets a stuck runner going again
    MergeRunner,
    /// Starts the desktop app again after a crash or a freeze
    Supervisor,
}

impl SystemMember {
    /// Every system member, in the order MEMBERS lists them.
    pub const ALL: [Self; 2] = [Self::MergeRunner, Self::Supervisor];

    /// Its definition's name, which its row shows as an agent's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MergeRunner => "merge-runner",
            Self::Supervisor => "supervisor",
        }
    }

    /// Its code, at the right of its row.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::MergeRunner => "MQ",
            Self::Supervisor => "SV",
        }
    }

    /// What it does, one sentence.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::MergeRunner => {
                "Tests and lands the channel's merges, on its cloud runner or this computer, \
                 and restarts or hands back a runner that lands nothing."
            }
            Self::Supervisor => {
                "Starts the desktop app again after a crash, or after a freeze of 5 minutes."
            }
        }
    }

    /// The id of its row in channel `channel_id`.
    #[must_use]
    pub fn row_id(self, channel_id: &str) -> String {
        format!("{SYSTEM_ID_PREFIX}{}:{channel_id}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_member_has_its_own_name_code_and_row_per_channel() {
        let [runner, supervisor] = SystemMember::ALL;
        assert_ne!(runner.name(), supervisor.name());
        assert_ne!(runner.code(), supervisor.code());
        assert_eq!(runner.row_id("c1"), "system:merge-runner:c1");
        assert_ne!(runner.row_id("c1"), runner.row_id("c2"));
    }
}
