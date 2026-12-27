//! The cleanup sweeper: launches a client started and never came back to
//! are cleaned, so they do not hold a slot.
//!
//! It runs at a caller's own `start`, for that tenant only (RLS): there is
//! no background process on the API's hosting. It touches only launches
//! that are mid-way and idle past [`ABANDONED_MS`], never the requesting
//! member's own (which the start resumes), never one that reached
//! `ready_server` (its client may have published it), never a wake, and
//! never a legacy row, which has no launch. Cleanup destroys only machines
//! with the launch's own generation.

use super::{run::sweep_one, Env, Failed, START_WITHIN_MS};
use crate::wire::{LaunchState, Phase};

/// How long a launch may sit idle before it is swept.
pub const ABANDONED_MS: i64 = 10 * 60 * 1000;
/// The most launches one start sweeps.
const PER_START: usize = 2;

/// Clean this tenant's abandoned launches, except `member`'s. Returns how
/// many it cleaned or moved on. Best effort: a store failure stops it.
pub async fn sweep(env: Env<'_>, member: &str, owner: &str) -> Result<usize, Failed> {
    let started = env.clock.now_ms();
    let before = started - ABANDONED_MS;
    let stale = env.store.stale(before).await?;
    let mut swept = 0;
    for launch in stale
        .iter()
        .filter(|l| abandoned(l, member))
        .take(PER_START)
    {
        if env.clock.now_ms() - started >= START_WITHIN_MS / 2 {
            break;
        }
        swept += usize::from(sweep_one(env, launch.id, owner, before).await?);
    }
    Ok(swept)
}

fn abandoned(launch: &crate::record::Launch, member: &str) -> bool {
    let mid_way = matches!(
        launch.state,
        LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending
    );
    mid_way && launch.phase != Phase::Wake && launch.member != member
}

#[cfg(test)]
mod tests;
