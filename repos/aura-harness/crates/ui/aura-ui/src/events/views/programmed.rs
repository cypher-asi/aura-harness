//! Programmed agents: permanent agents whose behavior is code, not a
//! model and a prompt (`docs/programmed-agents.md`). The app starts each
//! itself; none can be assigned work, given a task or chatted with. Each
//! running one is an instance ([`ProgrammedInstance`]), listed in AGENTS
//! under its definition and, for the channels it serves, in MEMBERS
//! after the agents.

use serde::{Deserialize, Serialize};

/// Hex-id prefix of a programmed agent's MEMBERS row; no agent id has a
/// colon.
pub const SYSTEM_ID_PREFIX: &str = "system:";

/// One programmed agent: its definition, defined here once as an LLM
/// agent's is in its Markdown file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgrammedAgent {
    /// Does a repo's final merges onto its target, on its cloud machine
    /// or on this computer: takes in the pushes, hands them to its merge
    /// runners' lanes (or tests them itself without lanes) and alone
    /// lands on the target
    MergeLeader,
    /// Owns one merge lane of a repo: tests the merges its leader assigns
    /// it and lands those that pass on its lane branch, never on the
    /// target
    MergeRunner,
    /// Starts the desktop app again after a crash or a freeze
    Supervisor,
}

impl ProgrammedAgent {
    /// Every programmed agent, in the order AGENTS and MEMBERS list them.
    pub const ALL: [Self; 3] = [Self::MergeLeader, Self::MergeRunner, Self::Supervisor];

    /// Its definition's name, which no user definition may take.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MergeLeader => "merge-leader",
            Self::MergeRunner => "merge-runner",
            Self::Supervisor => "supervisor",
        }
    }

    /// The programmed agent named `name`, if one is.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.name() == name)
    }

    /// The abbreviation it is shown with until the registry reserved one
    /// (the registry gives these same letters while no other definition
    /// holds them).
    #[must_use]
    pub const fn preferred_abbreviation(self) -> &'static str {
        match self {
            Self::MergeLeader => "MLE",
            Self::MergeRunner => "MRU",
            Self::Supervisor => "SUP",
        }
    }

    /// What it does, one sentence.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::MergeLeader => {
                "Lands the channel's merges on its target, on its cloud machine or this \
                 computer: takes in pushes, gives them to its merge runners' lanes, and alone \
                 does the final merge."
            }
            Self::MergeRunner => {
                "Owns one merge lane: tests the merges its leader gives it and lands those \
                 that pass on the lane, for the leader to merge onto the target."
            }
            Self::Supervisor => {
                "Starts the desktop app again after a crash, or after a freeze of 5 minutes."
            }
        }
    }

    /// What AGENTS says of it while no instance runs.
    #[must_use]
    pub const fn no_instance(self) -> &'static str {
        match self {
            Self::MergeLeader => {
                "No merge leader runs. One starts with a channel's merge queue, once its \
                 project has a repo."
            }
            Self::MergeRunner => {
                "No merge runner runs. The app starts one per lane its repo's \
                 .aura/merge-lanes.toml names; without lanes the leader tests every merge."
            }
            Self::Supervisor => {
                "No supervisor runs. The desktop app starts one unless AURA_SUPERVISE=0; the \
                 terminal app runs without."
            }
        }
    }

    /// The id of its MEMBERS row in channel `channel_id`.
    #[must_use]
    pub fn row_id(self, channel_id: &str) -> String {
        format!("{SYSTEM_ID_PREFIX}{}:{channel_id}", self.name())
    }
}

/// How a programmed agent's instance stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    /// Doing its work now
    Running,
    /// Up, with nothing to do
    #[default]
    Idle,
    /// In trouble: it can't be reached, can't start, or a run went silent
    Stuck,
    /// Stopped, by the user or by the app
    Stopped,
}

impl InstanceState {
    /// Its word, as a row or panel says it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Idle => "idle",
            Self::Stuck => "stuck",
            Self::Stopped => "stopped",
        }
    }
}

/// Where an instance runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum InstancePlace {
    /// On this computer, in the app or beside it
    #[default]
    Local,
    /// On a cloud machine of its own
    Cloud {
        /// The machine (`aura-queue-8ca31cee`)
        machine: String,
    },
}

impl InstancePlace {
    /// Its words: `this computer`, or the machine.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Local => "this computer",
            Self::Cloud { machine } => machine,
        }
    }
}

/// Something an instance did, for its RECENT.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceEvent {
    /// When, in Unix milliseconds
    pub at_ms: u64,
    /// What happened, a short line
    pub text: String,
}

/// A running programmed agent, as AGENTS lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgrammedInstance {
    /// The programmed agent it is an instance of
    pub agent: ProgrammedAgent,
    /// Its code: the definition's abbreviation and a number (`MRU1`)
    pub code: String,
    /// What it is kept by: a repo's common dir, or `app`
    pub key: String,
    /// What it serves: the repo's name, or `desktop app`
    pub label: String,
    /// How it stands
    pub state: InstanceState,
    /// Where it runs
    pub place: InstancePlace,
    /// When it started, in Unix milliseconds, when known
    #[serde(default)]
    pub started_ms: Option<u64>,
    /// What it does now
    #[serde(default)]
    pub title: String,
    /// What is wrong, while something is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The channels whose MEMBERS list it
    #[serde(default)]
    pub channels: Vec<String>,
    /// Whether it may be stopped now
    #[serde(default)]
    pub stoppable: bool,
    /// What it did lately, the newest last
    #[serde(default)]
    pub recent: Vec<InstanceEvent>,
    /// Where its whole log is, when it has one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

impl ProgrammedInstance {
    /// An instance of `agent` with `code`, kept by `key` and serving
    /// `label`, idle on this computer and saying nothing yet.
    #[must_use]
    pub fn new(agent: ProgrammedAgent, code: &str, key: &str, label: &str) -> Self {
        Self {
            agent,
            code: code.to_string(),
            key: key.to_string(),
            label: label.to_string(),
            state: InstanceState::Idle,
            place: InstancePlace::Local,
            started_ms: None,
            title: String::new(),
            error: None,
            channels: Vec::new(),
            stoppable: false,
            recent: Vec::new(),
            log: None,
        }
    }
}

/// What the user asked of a programmed agent's instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ProgrammedAction {
    /// Stop the instance with `code` (a merge leader: its repo's queue
    /// goes back to this computer)
    Stop {
        /// The instance's code
        code: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_programmed_agent_has_its_own_name_abbreviation_and_row_per_channel() {
        let [leader, runner, supervisor] = ProgrammedAgent::ALL;
        let names = [leader.name(), runner.name(), supervisor.name()];
        let letters = ProgrammedAgent::ALL.map(ProgrammedAgent::preferred_abbreviation);
        for (at, name) in names.iter().enumerate() {
            assert!(!names[at + 1..].contains(name), "{name} twice");
            assert!(
                !letters[at + 1..].contains(&letters[at]),
                "{} twice",
                letters[at]
            );
        }
        assert_eq!(leader.row_id("c1"), "system:merge-leader:c1");
        assert_eq!(runner.row_id("c1"), "system:merge-runner:c1");
        assert_ne!(leader.row_id("c1"), leader.row_id("c2"));
        for agent in ProgrammedAgent::ALL {
            assert_eq!(ProgrammedAgent::named(agent.name()), Some(agent));
            assert!(!agent.no_instance().is_empty());
        }
        assert_eq!(ProgrammedAgent::named("rust-engineer"), None);
    }

    #[test]
    fn an_instance_round_trips_through_json() {
        let mut instance = ProgrammedInstance::new(
            ProgrammedAgent::MergeLeader,
            "MLE1",
            "/repo/.git",
            "aura-harness",
        );
        instance.state = InstanceState::Stuck;
        instance.place = InstancePlace::Cloud {
            machine: "aura-queue-8ca3".to_string(),
        };
        instance.started_ms = Some(1_700_000_000_000);
        instance.error = Some("can't be reached".to_string());
        instance.channels = vec!["c1".to_string()];
        instance.recent = vec![InstanceEvent {
            at_ms: 1,
            text: "started".to_string(),
        }];
        let json = serde_json::to_string(&instance).expect("serialize");
        let back: ProgrammedInstance = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, instance);
        let stop = ProgrammedAction::Stop {
            code: "MLE1".to_string(),
        };
        let json = serde_json::to_string(&stop).expect("serialize");
        assert_eq!(json, r#"{"kind":"stop","code":"MLE1"}"#);
    }

    #[test]
    fn a_definition_says_whether_it_is_programmed_and_older_views_read_as_not() {
        let definition = crate::events::AgentDefinitionSummary {
            name: "supervisor".to_string(),
            programmed: Some(ProgrammedAgent::Supervisor),
            ..crate::events::AgentDefinitionSummary::default()
        };
        let json = serde_json::to_string(&definition).expect("serialize");
        let back: crate::events::AgentDefinitionSummary =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, definition);
        let old: crate::events::AgentDefinitionSummary =
            serde_json::from_str(r#"{"name":"reviewer","description":""}"#).expect("old view");
        assert_eq!(old.programmed, None);
    }
}
