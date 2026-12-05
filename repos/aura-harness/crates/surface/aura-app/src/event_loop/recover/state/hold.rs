//! [`Hold`]: why an agent is held, and when it goes on.

/// Why an agent is held, and when it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Hold {
    /// The model refused its sign-in: it waits for one to work again
    SignIn {
        why: String,
        /// Not resumed before this time
        not_before: u64,
        /// The pause's cooldown, which the next pause doubles
        cooldown: u64,
        /// A model call worked, or the user signed in, since it paused
        cleared: bool,
        /// When it is tried anyway, uncleared
        probe_at: u64,
        /// When it paused
        since: u64,
    },
    /// Its turn failed on transient trouble; retry `attempt` is due at `due`
    Turn { why: String, attempt: u32, due: u64 },
    /// A plan or credit limit ran out. It goes on at `until`, when its
    /// error named the reset, or once `cleared`, or is tried at
    /// `probe_at` when it named none
    PlanLimit {
        why: String,
        until: Option<u64>,
        cleared: bool,
        probe_at: Option<u64>,
    },
    /// Its cloud start failed; retry `attempt` is due at `due`
    Start {
        why: String,
        attempt: u32,
        due: u64,
        /// Its project failed the start, not its machine
        blocked: bool,
    },
    /// The cloud build failed its start, as it fails every start: it
    /// starts again once that build `changed`
    CloudBinary { why: String, changed: bool },
}

impl Hold {
    /// Whether it goes on at `now`.
    pub(super) fn is_due(&self, now: u64) -> bool {
        match self {
            Self::SignIn {
                not_before,
                cleared,
                ..
            } => *cleared && now >= *not_before,
            Self::PlanLimit { until, cleared, .. } => {
                *cleared || until.is_some_and(|until| now >= until)
            }
            Self::Turn { due, .. } | Self::Start { due, .. } => now >= *due,
            Self::CloudBinary { changed, .. } => *changed,
        }
    }

    /// When it is probed, if it is a pause nothing has ended by `now` and
    /// its probe is due.
    pub(super) fn probe_due(&self, now: u64) -> Option<u64> {
        let at = match self {
            Self::SignIn { probe_at, .. } => Some(*probe_at),
            Self::PlanLimit { probe_at, .. } => *probe_at,
            _ => None,
        }?;
        (!self.is_due(now) && now >= at).then_some(at)
    }

    /// When it came or comes due, to let the longest due go first.
    pub(super) fn due_at(&self) -> u64 {
        match self {
            Self::SignIn { not_before, .. } => *not_before,
            Self::PlanLimit { until, .. } => until.unwrap_or(0),
            Self::Turn { due, .. } | Self::Start { due, .. } => *due,
            Self::CloudBinary { .. } => 0,
        }
    }

    /// Whether it is let go as a probe: a pause nothing cleared.
    pub(crate) const fn is_probe(&self) -> bool {
        matches!(
            self,
            Self::SignIn { cleared: false, .. }
                | Self::PlanLimit {
                    cleared: false,
                    until: None,
                    ..
                }
        )
    }
}
