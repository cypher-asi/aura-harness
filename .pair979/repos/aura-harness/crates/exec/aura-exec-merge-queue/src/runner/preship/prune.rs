//! Scratch refs a ship left behind: one that died between its push and
//! its delete leaves its `refs/aura-preship/*` ref on the remote. The
//! runner deletes a ref it has seen at the same commit for
//! [`SCRATCH_TTL`], during its branch intake.

use super::PRESHIP_REFS;
use crate::config::GIT_TIMEOUT;
use crate::git;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a scratch ref may sit unchanged before the runner deletes it.
pub const SCRATCH_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// The scratch refs the runner has seen, with the commit and when it
/// first saw them at it. Memory only: a restart only puts deletes off.
#[derive(Debug, Default)]
pub struct ScratchRefs {
    seen: HashMap<String, (String, Instant)>,
}

impl ScratchRefs {
    /// Take in what the remote lists; the refs, with their commits, that
    /// have sat at one commit longer than `ttl`.
    fn note(
        &mut self,
        listed: &[(String, String)],
        now: Instant,
        ttl: Duration,
    ) -> Vec<(String, String)> {
        self.seen
            .retain(|name, _| listed.iter().any(|(listed, _)| listed == name));
        let mut stale = Vec::new();
        for (name, sha) in listed {
            let first = match self.seen.get(name) {
                Some((seen, at)) if seen == sha => *at,
                _ => {
                    self.seen.insert(name.clone(), (sha.clone(), now));
                    now
                }
            };
            if now.saturating_duration_since(first) >= ttl {
                stale.push((name.clone(), sha.clone()));
            }
        }
        stale
    }

    /// List the remote's scratch refs and delete those unchanged for
    /// [`SCRATCH_TTL`], each only at the commit it was seen at; how many
    /// went.
    ///
    /// # Errors
    /// The remote couldn't be listed.
    pub(crate) async fn prune_verified(
        &mut self,
        top: &Path,
        remote: &str,
        id: Option<u64>,
    ) -> Result<usize, crate::QueueError> {
        let pattern = format!("{PRESHIP_REFS}*");
        let listed = git::ok(top, &["ls-remote", remote, &pattern], GIT_TIMEOUT).await?;
        let listed: Vec<(String, String)> = listed
            .lines()
            .filter_map(|line| {
                let (sha, name) = line.split_once('\t')?;
                Some((name.trim().to_string(), sha.trim().to_string()))
            })
            .collect();
        let mut gone = 0;
        for (name, sha) in self.note(&listed, Instant::now(), SCRATCH_TTL) {
            let lease = format!("--force-with-lease={name}:{sha}");
            let _destination = match id {
                Some(id) => Some(crate::forge::destination::verify_push(top, remote, id).await?),
                None => None,
            };
            let deleted = git::run(
                top,
                &["push", remote, &lease, "--delete", &name],
                GIT_TIMEOUT,
            )
            .await;
            match deleted {
                Ok(out) if out.ok => {
                    self.seen.remove(&name);
                    gone += 1;
                }
                Ok(out) => {
                    tracing::debug!(%name, stderr = %out.stderr, "Could not delete a stale pre-ship ref");
                }
                Err(error) => {
                    tracing::debug!(%name, %error, "Could not delete a stale pre-ship ref");
                }
            }
        }
        Ok(gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, sha)| ((*name).to_string(), (*sha).to_string()))
            .collect()
    }

    #[test]
    fn a_ref_goes_stale_only_after_sitting_at_one_commit() {
        let ttl = Duration::from_secs(60);
        let start = Instant::now();
        let mut refs = ScratchRefs::default();
        let a = listed(&[("refs/aura-preship/a", "1")]);
        assert!(refs.note(&a, start, ttl).is_empty());
        assert!(refs
            .note(&a, start + Duration::from_secs(30), ttl)
            .is_empty());
        let moved = listed(&[("refs/aura-preship/a", "2")]);
        assert!(
            refs.note(&moved, start + Duration::from_secs(61), ttl)
                .is_empty(),
            "it moved, so its clock starts again"
        );
        let stale = refs.note(&moved, start + Duration::from_secs(122), ttl);
        assert_eq!(stale, moved);
    }

    #[test]
    fn refs_gone_from_the_remote_are_forgotten() {
        let ttl = Duration::from_secs(60);
        let start = Instant::now();
        let mut refs = ScratchRefs::default();
        refs.note(&listed(&[("refs/aura-preship/a", "1")]), start, ttl);
        refs.note(&[], start + Duration::from_secs(10), ttl);
        let back = listed(&[("refs/aura-preship/a", "1")]);
        assert!(refs
            .note(&back, start + Duration::from_secs(61), ttl)
            .is_empty());
    }
}
