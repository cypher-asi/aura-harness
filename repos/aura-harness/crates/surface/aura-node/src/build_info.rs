//! Which build this node runs and when it started, as `/health` reports
//! it without a token (`docs/merge-queue-runner.md` §3, "Reading a runner
//! from outside").
//!
//! The commit comes from the build, not from the machine: `aura-app`'s
//! build script stamps it (`AURA_GIT_SHA`), and the binary's entry point
//! hands it down with [`stamp_git_sha`] before it starts the node. This
//! crate has no build script of its own, so a commit doesn't rebuild it
//! and everything above it. A node started without the stamp (the
//! standalone `aura-node` binary, a container) falls back to the
//! container's `AURA_HARNESS_GIT_SHA`.
//!
//! # Invariants
//!
//! - Nothing here is secret: a public commit and two times.
//! - Only 7 to 40 ASCII hex digits count as a commit; anything else is
//!   no commit, so `/health` never echoes an arbitrary variable.
//! - The first stamp wins, and the start is recorded once: by
//!   [`mark_started`] when the node starts, else on the first read.
//! - The machine's boot time is read once, with the start, from
//!   `/proc/stat` (a tiny procfs read), never per request. Off Linux, or
//!   when it can't be read, it is unknown.

use std::sync::OnceLock;
use std::time::Instant;

use chrono::{DateTime, SecondsFormat, Utc};

/// The container images' variable (`Dockerfile`'s `ARG GIT_SHA`).
const IMAGE_GIT_SHA: &str = "AURA_HARNESS_GIT_SHA";

static GIT_SHA: OnceLock<String> = OnceLock::new();
static STARTED: OnceLock<Started> = OnceLock::new();

/// When this node started, and when its machine booted.
struct Started {
    at: DateTime<Utc>,
    instant: Instant,
    machine_booted_at: Option<DateTime<Utc>>,
}

/// When this node started, as `/health` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Uptime {
    /// When this node process started, RFC 3339 in UTC
    pub(crate) started_at: String,
    /// Seconds since then, on the monotonic clock
    pub(crate) uptime_secs: u64,
    /// When the machine booted, RFC 3339 in UTC, when known
    pub(crate) machine_booted_at: Option<String>,
}

/// Name `sha` as the commit this build was made from. The first valid
/// stamp wins; one that isn't 7 to 40 hex digits is ignored.
pub fn stamp_git_sha(sha: &str) {
    if let Some(sha) = valid_sha(sha) {
        // A later stamp loses on purpose: the build has one commit.
        let _ = GIT_SHA.set(sha.to_string());
    }
}

/// The commit this build was made from: the stamp, else the container's
/// variable, else `None`.
pub(crate) fn git_sha() -> Option<String> {
    if let Some(sha) = GIT_SHA.get() {
        return Some(sha.clone());
    }
    let image = std::env::var(IMAGE_GIT_SHA).ok()?;
    valid_sha(&image).map(str::to_string)
}

/// Record that the node starts now, and read its machine's boot time.
pub(crate) fn mark_started() {
    started();
}

/// When this node started and its machine booted.
pub(crate) fn uptime() -> Uptime {
    let started = started();
    Uptime {
        started_at: rfc3339(started.at),
        uptime_secs: started.instant.elapsed().as_secs(),
        machine_booted_at: started.machine_booted_at.map(rfc3339),
    }
}

fn started() -> &'static Started {
    STARTED.get_or_init(|| Started {
        at: Utc::now(),
        instant: Instant::now(),
        machine_booted_at: machine_booted_at(),
    })
}

/// `sha` trimmed, when it is 7 to 40 ASCII hex digits.
fn valid_sha(sha: &str) -> Option<&str> {
    let sha = sha.trim();
    let hex = sha.bytes().all(|byte| byte.is_ascii_hexdigit());
    ((7..=40).contains(&sha.len()) && hex).then_some(sha)
}

/// The machine's boot time from `/proc/stat`; `None` off Linux or when
/// it can't be read.
fn machine_booted_at() -> Option<DateTime<Utc>> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    DateTime::from_timestamp(parse_btime(&stat)?, 0)
}

/// The `btime` line of `/proc/stat`: the boot time, Unix seconds.
fn parse_btime(stat: &str) -> Option<i64> {
    let value = stat.lines().find_map(|line| line.strip_prefix("btime "))?;
    value.trim().parse().ok().filter(|seconds| *seconds > 0)
}

fn rfc3339(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests;
