//! Following a check's log while it runs, for the steps it names itself
//! (`queue-check: stage: <key>`, [`crate::progress::STAGE_PREFIX`]).
//!
//! The log is read every [`FOLLOW_EVERY`] from where the last read
//! stopped, whole lines only; a log shorter than that offset was made
//! again, and is read from its start. The log of the check before is
//! removed first, so a line it printed is never read as this check's.

use super::GitIntegrator;
use crate::progress::{stage_in_line, Stage};
use std::future::Future;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// How often a running check's log is read.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);
/// Most bytes one read takes in; the rest waits for the next.
const READ_BYTES: u64 = 4 * 1024 * 1024;
/// Longest line kept whole; a stage line is far shorter.
const LINE_BYTES: usize = 4096;

impl GitIntegrator {
    /// Run `check`, which writes its output to `log`, marking each step
    /// its output names as it comes.
    pub(super) async fn following<F: Future>(&self, log: &Path, check: F) -> F::Output {
        // Gone already is fine: the check makes it anew.
        let _ = tokio::fs::remove_file(log).await;
        let mut follower = LogFollower::default();
        let mut tick = tokio::time::interval(FOLLOW_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tokio::pin!(check);
        loop {
            tokio::select! {
                biased;
                out = &mut check => return out,
                _ = tick.tick() => {
                    for stage in follower.read(log).await {
                        self.mark(stage);
                    }
                }
            }
        }
    }
}

/// Where a log was read up to, and the line it stopped in the middle of.
#[derive(Debug, Default)]
pub(super) struct LogFollower {
    offset: u64,
    partial: Vec<u8>,
    /// The line read into was longer than [`LINE_BYTES`]: the rest of it
    /// is skipped, up to its end
    skipping: bool,
}

impl LogFollower {
    /// The stages the lines `log` gained since the last read name; none
    /// when it can't be read.
    pub(super) async fn read(&mut self, log: &Path) -> Vec<Stage> {
        match self.new_bytes(log).await {
            Ok(bytes) => self.take(&bytes),
            Err(_) => Vec::new(),
        }
    }

    async fn new_bytes(&mut self, log: &Path) -> std::io::Result<Vec<u8>> {
        let mut file = tokio::fs::File::open(log).await?;
        let len = file.metadata().await?.len();
        if len < self.offset {
            *self = Self::default();
        }
        file.seek(std::io::SeekFrom::Start(self.offset)).await?;
        let mut bytes = Vec::new();
        file.take(READ_BYTES).read_to_end(&mut bytes).await?;
        self.offset += u64::try_from(bytes.len()).unwrap_or(0);
        Ok(bytes)
    }

    /// Take in `bytes`, the log's next ones; the stages its now whole
    /// lines name.
    pub(super) fn take(&mut self, bytes: &[u8]) -> Vec<Stage> {
        let mut stages = Vec::new();
        for &byte in bytes {
            if byte == b'\n' {
                if !self.skipping {
                    stages.extend(stage_in_line(&String::from_utf8_lossy(&self.partial)));
                }
                self.partial.clear();
                self.skipping = false;
            } else if !self.skipping {
                self.partial.push(byte);
                if self.partial.len() > LINE_BYTES {
                    self.partial.clear();
                    self.skipping = true;
                }
            }
        }
        stages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_line_split_across_reads_counts_once_it_is_whole() {
        let mut follower = LogFollower::default();
        assert!(follower
            .take(b"running 3 tests\nqueue-check: st")
            .is_empty());
        assert!(follower.take(b"age: postgres").is_empty(), "not ended yet");
        assert_eq!(follower.take(b"\ntest ok\n"), [Stage::Postgres]);
        assert!(follower.take(b"queue-check: stage: bogus\n").is_empty());
    }

    #[test]
    fn the_rest_of_an_overlong_line_is_never_a_stage_line() {
        let mut follower = LogFollower::default();
        let mut long = vec![b'x'; LINE_BYTES + 1];
        long.extend_from_slice(b"queue-check: stage: postgres\n");
        assert!(follower.take(&long).is_empty());
        assert_eq!(
            follower.take(b"queue-check: stage: testing\n"),
            [Stage::Testing]
        );
    }

    #[tokio::test]
    async fn a_log_made_again_is_read_from_its_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("check.log");
        let mut follower = LogFollower::default();
        assert!(follower.read(&log).await.is_empty(), "no log yet");
        std::fs::write(&log, "a long first line of the build\nmore\n").unwrap();
        assert!(follower.read(&log).await.is_empty());
        std::fs::write(&log, "queue-check: stage: postgres\n").unwrap();
        assert_eq!(follower.read(&log).await, [Stage::Postgres]);
        assert!(follower.read(&log).await.is_empty(), "read once");
    }
}
