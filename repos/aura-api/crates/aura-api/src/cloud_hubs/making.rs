//! [`Making`]: where making one user's cloud hub stands, kept between
//! the polls that drive it (a Vercel Function does no work after it
//! answers, so each request runs a few steps and saves where it got to).

use super::boxd::BuildSnapshot;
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
    /// Start the job that checks the restored release's sha256 and
    /// installs the hub's unit.
    Build,
    /// Wait for that job.
    BuildWait,
    /// The hub's own checks: `--cloud`, `aura-hub`, no sudo, no
    /// `local-shell`.
    Checks,
    /// Tell the hub its machine's name. Kept as `key` on the wire: it
    /// gave the hub a boxd key of its own until hubs were made without
    /// one (`aura-in-the-cloud.md` C34).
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
            Self::Build => "checking the hub's release on it",
            Self::BuildWait => {
                "installing the hub's build and its service (user aura-hub, no sudo)"
            }
            Self::Checks => {
                "checking the hub runs --cloud as aura-hub, without sudo or local-shell"
            }
            Self::Key => {
                "telling the hub its machine (it gets no boxd key of its own yet, so it places no \
                 machines)"
            }
            Self::Grant => "granting the hub's own key with your ZID sign-in",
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
    /// The sha256 of the release the hub's machine was restored from: the
    /// release CI published when the machine was made. Rows from before
    /// hubs were restored from it may also name a `holder`, which is
    /// ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// That release's build id (the first 16 hex of its blake3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// The made hub's machine is hibernated (`POST /v1/hub/cloud/sleep`);
    /// the next make wakes it.
    #[serde(default)]
    pub asleep: bool,
    /// Where a wake goes once the machine runs again: [`Step::Done`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_wake: Option<Step>,
    /// A failure whose clean-up didn't finish; the next request retries it.
    #[serde(default)]
    pub cleanup_pending: bool,
    /// This attempt wakes a made hub: a failure leaves the hub as it was,
    /// never destroys it.
    #[serde(default)]
    pub refreshing: bool,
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
            build: None,
            asleep: false,
            after_wake: None,
            cleanup_pending: false,
            refreshing: false,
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

    /// Wake this made, asleep hub at `now_ms`. Not a new attempt: the
    /// day's limit isn't touched. The hub keeps the release it was made
    /// from: a newer one is only installed by making the hub again
    /// ([`Self::noting_newer`]).
    pub fn begin_wake(&mut self, now_ms: i64) {
        self.after_wake = Some(Step::Done);
        self.state = MakeState::Making;
        self.step = Step::Running;
        self.refreshing = true;
        self.reason = None;
        self.retries = 0;
        self.started_at_ms = now_ms;
        self.updated_at_ms = now_ms;
    }

    /// Make the hub's machine from `release` from here on.
    pub fn take_release(&mut self, release: &BuildSnapshot) {
        self.sha256 = Some(release.sha256.clone());
        self.build = Some(release.build.clone());
    }

    /// This made hub as answered when `release` is the one published: a
    /// hub on an older release says that it keeps it. Not kept.
    #[must_use]
    pub fn noting_newer(mut self, release: &BuildSnapshot) -> Self {
        if self.reason.is_none() && self.sha256.as_deref() != Some(release.sha256.as_str()) {
            self.reason = Some(format!(
                "A newer cloud release ({}) is published; this hub keeps its release until it \
                 is destroyed and made again.",
                release.build
            ));
        }
        self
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
            "refreshing": self.refreshing,
            "asleep": self.asleep,
            "build": self.build,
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
