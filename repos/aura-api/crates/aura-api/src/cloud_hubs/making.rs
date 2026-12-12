//! [`Making`]: where making one user's cloud hub stands, kept between
//! the polls that drive it (a Vercel Function does no work after it
//! answers, so each request runs a few steps and saves where it got to).

use aura_db::Uuid;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How long making a hub may take before it is given up and cleaned up.
pub const DEADLINE_MS: i64 = 20 * 60 * 1000;
/// How many new hubs one user may start in a day.
pub const STARTS_PER_DAY: usize = 3;
/// A day, in ms.
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How many transient boxd errors in a row one step may meet.
pub const MAX_RETRIES: u32 = 10;

/// Making, made, or given up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MakeState {
    /// Steps are left; poll again.
    Making,
    /// The hub is made and started.
    Ready,
    /// It stopped for good; what it made was cleaned up (unless
    /// [`Making::cleanup_pending`]).
    Failed,
}

impl MakeState {
    /// Its wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Making => "making",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

/// The steps, in order. Each is safe to run again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Find the user's hub machine, or create it.
    Machine,
    /// Wait until it runs; check boxd's view of it.
    Running,
    /// Start the job that installs the build and the hub's unit.
    Build,
    /// Wait for that job.
    BuildWait,
    /// The hub's own checks: `--cloud`, `aura-hub`, no sudo, no
    /// `local-shell`.
    Checks,
    /// Mint the hub's `org`-kind key, check the fence, hand it over.
    Key,
    /// Register the `hubs` row and grant the hub's own key.
    Grant,
    /// Restart the hub with its key and grant.
    Start,
    /// Nothing left.
    Done,
}

impl Step {
    /// Its wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Machine => "machine",
            Self::Running => "running",
            Self::Build => "build",
            Self::BuildWait => "build_wait",
            Self::Checks => "checks",
            Self::Key => "key",
            Self::Grant => "grant",
            Self::Start => "start",
            Self::Done => "done",
        }
    }

    /// What it does, for the user.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Machine => "making your hub's machine (private, isolated)",
            Self::Running => "waiting for the machine to start",
            Self::Build => "putting the hub's build on it",
            Self::BuildWait => {
                "installing the hub's build and its service (user aura-hub, no sudo)"
            }
            Self::Checks => {
                "checking the hub runs --cloud as aura-hub, without sudo or local-shell"
            }
            Self::Key => "giving the hub a boxd key of its own that can't reach its machine",
            Self::Grant => "granting the hub's own key with your zID sign-in",
            Self::Start => "starting the hub",
            Self::Done => "your cloud hub runs",
        }
    }

    /// The step after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Machine => Self::Running,
            Self::Running => Self::Build,
            Self::Build => Self::BuildWait,
            Self::BuildWait => Self::Checks,
            Self::Checks => Self::Key,
            Self::Key => Self::Grant,
            Self::Grant => Self::Start,
            Self::Start | Self::Done => Self::Done,
        }
    }
}

/// One user's hub being made, as kept (no secret is ever in it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Making {
    /// The hub's boxd machine: [`machine_name`] of the user.
    pub machine: String,
    pub state: MakeState,
    pub step: Step,
    /// Why it failed, or the transient error the step is retrying.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Transient errors in a row on this step.
    #[serde(default)]
    pub retries: u32,
    /// The `hubs` row registered for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_id: Option<Uuid>,
    /// The sha256 of the build this attempt installs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// A failure whose clean-up didn't finish; the next request retries it.
    #[serde(default)]
    pub cleanup_pending: bool,
    /// When this attempt started, and when it last changed, in ms.
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
    /// A request runs steps until then; others only read.
    #[serde(default)]
    pub lease_until_ms: i64,
    /// When each attempt in the last day started, for the rate limit.
    #[serde(default)]
    pub starts_ms: Vec<i64>,
}

impl Making {
    /// A new attempt at `now_ms` for the hub machine `machine`, keeping
    /// the starts of earlier ones from the last day.
    #[must_use]
    pub fn start(machine: String, earlier: Option<&Self>, now_ms: i64) -> Self {
        let mut starts_ms: Vec<i64> = earlier
            .map(|m| m.starts_ms.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|at| now_ms.saturating_sub(*at) < DAY_MS)
            .collect();
        starts_ms.push(now_ms);
        Self {
            machine,
            state: MakeState::Making,
            step: Step::Machine,
            reason: None,
            retries: 0,
            hub_id: None,
            sha256: None,
            cleanup_pending: false,
            started_at_ms: now_ms,
            updated_at_ms: now_ms,
            lease_until_ms: 0,
            starts_ms,
        }
    }

    /// Whether another attempt may start at `now_ms`.
    #[must_use]
    pub fn may_start(&self, now_ms: i64) -> bool {
        self.starts_ms
            .iter()
            .filter(|at| now_ms.saturating_sub(**at) < DAY_MS)
            .count()
            < STARTS_PER_DAY
    }

    /// Whether another request runs its steps at `now_ms`.
    #[must_use]
    pub const fn is_leased(&self, now_ms: i64) -> bool {
        self.lease_until_ms > now_ms
    }

    /// Whether the attempt is past [`DEADLINE_MS`] at `now_ms`.
    #[must_use]
    pub const fn is_overdue(&self, now_ms: i64) -> bool {
        now_ms.saturating_sub(self.started_at_ms) > DEADLINE_MS
    }

    /// What the routes answer.
    #[must_use]
    pub fn view(&self) -> Value {
        json!({
            "state": self.state.as_str(),
            "step": self.step.as_str(),
            "step_text": self.step.describe(),
            "machine": self.machine,
            "hub_id": self.hub_id,
            "reason": self.reason,
            "started_at_ms": self.started_at_ms,
            "updated_at_ms": self.updated_at_ms,
        })
    }
}

/// The hub machine of the aura-api user `user_id`: one name per user, so
/// boxd itself refuses a second machine of that name.
#[must_use]
pub fn machine_name(user_id: Uuid) -> String {
    format!("aura-hub-{}", user_id.simple())
}

/// The name of the hub's own boxd key: the machine's.
#[must_use]
pub fn key_name(machine: &str) -> String {
    machine.to_string()
}
