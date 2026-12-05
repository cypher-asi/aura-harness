//! A workflow's runs, as the right-hand panel lists them: each run's
//! status and timing, and the steps it took, node by node.

use crate::components::StatusDot;
use aura_ui::icon::Icon;

/// How a run, or one of its steps, stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Pending,
    Running,
    Ok,
    Failed,
    Cancelled,
}

impl RunStatus {
    /// The shared status dot it is drawn with.
    #[must_use]
    pub const fn dot(self) -> StatusDot {
        match self {
            Self::Pending => StatusDot::Waiting,
            Self::Running => StatusDot::Busy,
            Self::Ok => StatusDot::Ok,
            Self::Failed => StatusDot::Failed,
            Self::Cancelled => StatusDot::Off,
        }
    }

    /// The kit icon the canvas and its run bar draw it with.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Pending => Icon::Pending,
            Self::Running => Icon::InProgress,
            Self::Ok => Icon::Succeeded,
            Self::Failed => Icon::Failed,
            Self::Cancelled => Icon::Idle,
        }
    }

    /// The theme color it is drawn in: running and done in the accent
    /// (the icon tells them apart), failed in `error`, the rest `muted`.
    #[must_use]
    pub const fn color(self, theme: &crate::Theme) -> ratatui::style::Color {
        match self {
            Self::Running | Self::Ok => theme.colors.success,
            Self::Failed => theme.colors.error,
            Self::Pending | Self::Cancelled => theme.colors.muted,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Ok => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One run of a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    /// What ignited it (`schedule 09:00`, `webhook /deploy`)
    pub ignition: String,
    pub status: RunStatus,
    /// When it started and ended, in Unix milliseconds
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    /// Its steps, in the order they ran
    pub steps: Vec<RunStep>,
}

impl Run {
    /// How long it ran, or has run by `now_ms`, in seconds.
    #[must_use]
    pub fn seconds(&self, now_ms: u64) -> u64 {
        self.ended_ms
            .unwrap_or(now_ms)
            .saturating_sub(self.started_ms)
            / 1000
    }

    /// Node `node`'s status in this run, if it got to it.
    #[must_use]
    pub fn status_of(&self, node: &str) -> Option<RunStatus> {
        self.steps
            .iter()
            .find(|step| step.node == node)
            .map(|step| step.status)
    }
}

/// One node's part in a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStep {
    /// The node it ran
    pub node: String,
    /// The agent instance that ran it: its code and its hex id
    pub agent_code: String,
    pub agent_id: String,
    pub status: RunStatus,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    /// What it was given and what it gave, in a line each
    pub inputs: String,
    pub outputs: String,
}

/// `seconds` as a short duration: `45s`, `3m 05s`, `2h 10m`.
#[must_use]
pub fn duration(seconds: u64) -> String {
    match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}
