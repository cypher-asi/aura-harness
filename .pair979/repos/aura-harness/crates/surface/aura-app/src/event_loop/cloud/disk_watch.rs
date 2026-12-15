//! Warning before a cloud machine's disk fills.
//!
//! Each refresh of the HOST publisher looks at every placed agent's
//! latest host sample. When a machine's disk passes
//! [`aura_engine_cloud::disk::PRUNE_AT`] full, the agent's chat gets one
//! system line saying how full it is and what happens next: its build
//! caches are cleared before the next turn, and turns stop at
//! [`aura_engine_cloud::disk::REFUSE_AT`]. It isn't said again until
//! the disk has dropped back under [`CLEAR_AT`].

use aura_core_protocol::cloud::HostStats;
use aura_core_types::AgentId;
use aura_engine_cloud::disk::{PRUNE_AT, REFUSE_AT};
use std::collections::HashSet;

/// Fraction full under which a warned machine counts as recovered.
pub(super) const CLEAR_AT: f64 = 0.80;

/// The machines warned of now, by agent.
#[derive(Debug, Default)]
pub(super) struct DiskWatch {
    warned: HashSet<AgentId>,
}

impl DiskWatch {
    /// What to tell `agent`'s chat about `stats`, once per crossing.
    pub(super) fn see(&mut self, agent: AgentId, stats: &HostStats) -> Option<String> {
        let share = stats.disk_share();
        if stats.disk_total_bytes == 0 {
            return None;
        }
        if share < CLEAR_AT {
            self.warned.remove(&agent);
            return None;
        }
        if share < PRUNE_AT || !self.warned.insert(agent) {
            return None;
        }
        Some(warning(stats, share))
    }
}

/// What `stats`' machine has free while its disk is at or over
/// [`PRUNE_AT`] full, for its row: "6.2 GiB free of 98.0 GiB". `None`
/// below that, or for a disk of unknown size.
pub(super) fn low_disk(stats: &HostStats) -> Option<String> {
    let low = stats.disk_total_bytes > 0 && stats.disk_share() >= PRUNE_AT;
    low.then(|| {
        let free = stats.disk_total_bytes.saturating_sub(stats.disk_used_bytes);
        format!("{} free of {}", gib(free), gib(stats.disk_total_bytes))
    })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn warning(stats: &HostStats, share: f64) -> String {
    let percent = |share: f64| (share * 100.0).round().clamp(0.0, 100.0) as u8;
    format!(
        "This agent's cloud machine is {}% full ({} of {}). Its build caches \
         (target/*/incremental) are cleared before its next turn; at {}% its turns stop until \
         space is freed (cargo clean, or delete large files in the workspace).",
        percent(share),
        gib(stats.disk_used_bytes),
        gib(stats.disk_total_bytes),
        percent(REFUSE_AT)
    )
}

#[allow(clippy::cast_precision_loss)]
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn stats(used_gib: u64) -> HostStats {
        HostStats {
            disk_used_bytes: used_gib * GIB,
            disk_total_bytes: 100 * GIB,
            ..HostStats::default()
        }
    }

    #[test]
    fn a_row_says_low_disk_from_85_percent_with_what_is_free() {
        assert_eq!(low_disk(&stats(84)), None);
        assert_eq!(
            low_disk(&stats(86)).as_deref(),
            Some("14.0 GiB free of 100.0 GiB")
        );
        assert_eq!(low_disk(&HostStats::default()), None, "unknown size");
    }

    #[test]
    fn a_machine_is_warned_once_until_it_recovers() {
        let mut watch = DiskWatch::default();
        let agent = AgentId::new([1; 32]);
        assert_eq!(watch.see(agent, &stats(70)), None);
        let said = watch.see(agent, &stats(86)).expect("warned");
        assert!(said.contains("86% full (86.0 GiB of 100.0 GiB)"), "{said}");
        assert!(said.contains("at 95% its turns stop"), "{said}");
        assert_eq!(watch.see(agent, &stats(90)), None, "once");
        assert_eq!(watch.see(agent, &stats(82)), None, "not yet recovered");
        assert_eq!(watch.see(agent, &stats(79)), None, "recovered");
        assert!(
            watch.see(agent, &stats(88)).is_some(),
            "full again: warned again"
        );
        let other = AgentId::new([2; 32]);
        assert!(
            watch.see(other, &stats(87)).is_some(),
            "each machine on its own"
        );
    }

    #[test]
    fn an_unknown_disk_size_is_never_warned_of() {
        let mut watch = DiskWatch::default();
        let unknown = HostStats::default();
        assert_eq!(watch.see(AgentId::new([1; 32]), &unknown), None);
    }
}
