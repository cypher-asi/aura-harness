//! Letting holds go in waves: at most [`Recovery::wave`] at once, the
//! next wave [`super::RELEASE_GAP`] later, so a sign-in that works again
//! doesn't start every waiting member at the same instant.

use super::{Hold, Recovery, RELEASE_WAVE};
use aura_core_types::AgentId;
use std::sync::atomic::Ordering;
use std::time::Duration;

impl Recovery {
    /// Recovery as the app runs it: holds let go in waves of
    /// [`RELEASE_WAVE`]. Tests, which expect every due hold let go at
    /// once, use [`Recovery::default`].
    pub(crate) fn paced() -> Self {
        let recovery = Self::default();
        recovery.set_wave(RELEASE_WAVE);
        recovery
    }

    /// Let go of at most `wave` holds at once (0: every due one).
    pub(crate) fn set_wave(&self, wave: usize) {
        self.wave.store(wave, Ordering::Relaxed);
    }

    /// Most holds let go at once.
    pub(crate) fn wave(&self) -> usize {
        match self.wave.load(Ordering::Relaxed) {
            0 => usize::MAX,
            wave => wave,
        }
    }

    /// Take the holds due at `now`, in no particular order, and the pause
    /// whose probe has been due longest, if any. A sign-in pause taken
    /// leaves its cooldown for the next one.
    #[cfg(test)]
    pub(crate) fn take_due(&self, now: u64) -> Vec<(AgentId, Hold)> {
        self.take_wave(now, usize::MAX).0
    }

    /// [`Self::take_due`], at most `wave` of them, longest due first; and
    /// whether more are due, for the next wave.
    pub(crate) fn take_wave(&self, now: u64, wave: usize) -> (Vec<(AgentId, Hold)>, bool) {
        let mut state = self.state();
        let mut due: Vec<(u64, String, AgentId)> = state
            .held
            .iter()
            .filter(|(_, hold)| hold.is_due(now))
            .map(|(agent, hold)| (hold.due_at(), agent.to_hex(), *agent))
            .collect();
        due.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let probe = state
            .held
            .iter()
            .filter_map(|(agent, hold)| Some((hold.probe_due(now)?, *agent)))
            .min_by_key(|(at, agent)| (*at, agent.to_hex()));
        let mut due: Vec<AgentId> = due.into_iter().map(|(_, _, agent)| agent).collect();
        due.extend(probe.map(|(_, agent)| agent));
        let more = due.len() > wave;
        due.truncate(wave);
        let mut taken = Vec::with_capacity(due.len());
        for agent in due {
            if let Some(hold) = state.held.remove(&agent) {
                if let Hold::SignIn { cooldown, .. } = &hold {
                    state.resumed.insert(agent, *cooldown);
                }
                taken.push((agent, hold));
            }
        }
        (taken, more)
    }

    /// Have the next wave come due after `gap`.
    pub(crate) fn wave_after(&self, gap: Duration) {
        let at = tokio::time::Instant::now() + gap;
        let mut next = self
            .next_wave
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if next.is_none_or(|next| at < next) {
            *next = Some(at);
            self.wave_set.notify_one();
        }
    }

    /// Resolves once the next wave is due. The loop then calls
    /// [`Self::take_wave_due`] and lets go of it.
    pub(crate) async fn wave_due(&self) {
        loop {
            let next = *self
                .next_wave
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match next {
                Some(at) => {
                    tokio::time::sleep_until(at).await;
                    return;
                }
                None => self.wave_set.notified().await,
            }
        }
    }

    /// Whether the next wave is due now; when it is, it counts as taken.
    pub(crate) fn take_wave_due(&self) -> bool {
        let mut next = self
            .next_wave
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = next.is_some_and(|at| tokio::time::Instant::now() >= at);
        if due {
            *next = None;
        }
        due
    }
}
