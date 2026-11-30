//! [`ShadowSync::verify_agent`]: the checker that compares the copy in
//! Postgres with the local record, entry by entry, down to the bytes; and
//! [`ShadowSync::verify_all`], which runs it on every agent either side
//! has. Both only read, on both sides.

use crate::sync::{ShadowSync, BATCH, BATCH_ROWS};
use crate::{DomainCheck, DomainFinding, ShadowError};
use aura_core_types::{AgentId, RecordEntry};
use aura_db::{head, heads, scan, AgentKey, TenantTx};
use aura_store_record::ReadStore;
use std::collections::HashSet;

/// What [`ShadowSync::verify_agent`] found for one agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verification {
    pub agent: AgentId,
    pub local_head: u64,
    pub remote_head: u64,
    /// How many entries both have and agree on
    pub matching: u64,
    /// The first entry they disagree on (hash, or body once opened), if
    /// any
    pub first_mismatch: Option<u64>,
}

/// How an agent's copy in Postgres stands against the local record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    /// The same head, every entry equal.
    Match,
    /// A correct prefix, not synced up yet: not a mismatch.
    Behind,
    /// The two disagree from this entry on.
    Mismatch(u64),
    /// Postgres has entries the local store doesn't.
    Ahead,
}

impl Verification {
    /// Whether Postgres holds exactly the local record.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.first_mismatch.is_none() && self.local_head == self.remote_head
    }

    /// How the copy stands; a mismatch outranks being ahead.
    #[must_use]
    pub const fn finding(&self) -> Finding {
        match self.first_mismatch {
            Some(seq) => Finding::Mismatch(seq),
            None if self.remote_head > self.local_head => Finding::Ahead,
            None if self.remote_head < self.local_head => Finding::Behind,
            None => Finding::Match,
        }
    }
}

/// What [`ShadowSync::verify_all`] found.
#[derive(Debug, Default)]
pub struct VerifyReport {
    /// Every agent with a local record, in the local store's order
    pub checked: Vec<Verification>,
    /// Agents only Postgres has entries for, with Postgres's head
    pub only_in_postgres: Vec<(AgentId, u64)>,
    /// Agents that couldn't be read, or `None` for a read of the whole
    /// list
    pub failed: Vec<(Option<AgentId>, ShadowError)>,
    /// Every domain of `ShadowSync::with_domains`, in its order
    pub domains: Vec<DomainCheck>,
    /// Domains that couldn't be read, by name
    pub domain_failures: Vec<(&'static str, ShadowError)>,
}

impl VerifyReport {
    /// Whether nothing is wrong: every copy matches or is behind, no
    /// agent is only in Postgres, no domain has a bad row, and every read
    /// worked.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.only_in_postgres.is_empty()
            && self.failed.is_empty()
            && self.domain_failures.is_empty()
            && self
                .domains
                .iter()
                .all(|check| check.finding() != DomainFinding::Bad)
            && self
                .checked
                .iter()
                .all(|check| matches!(check.finding(), Finding::Match | Finding::Behind))
    }
}

impl ShadowSync {
    /// Compare every agent's record in Postgres with the local one, find
    /// the agents only Postgres has, and compare every domain. One
    /// agent's or domain's failure doesn't stop the others.
    pub async fn verify_all(&self) -> VerifyReport {
        let mut report = self.verify_records().await;
        for check in self.verify_domains().await {
            match check {
                Ok(check) => report.domains.push(check),
                Err(failure) => report.domain_failures.push(failure),
            }
        }
        report
    }

    /// The record's part of [`Self::verify_all`].
    async fn verify_records(&self) -> VerifyReport {
        let mut report = VerifyReport::default();
        let local = match self.blocking(|store| store.agents_with_records()).await {
            Ok(agents) => agents,
            Err(err) => {
                report.failed.push((None, err));
                return report;
            }
        };
        for &agent in &local {
            match self.verify_agent(agent).await {
                Ok(check) => report.checked.push(check),
                Err(err) => report.failed.push((Some(agent), err)),
            }
        }
        match self.remote_heads().await {
            Ok(remote) => {
                let known: HashSet<AgentId> = local.into_iter().collect();
                report.only_in_postgres = remote
                    .into_iter()
                    .filter(|(agent, seq)| *seq > 0 && !known.contains(agent))
                    .collect();
            }
            Err(err) => report.failed.push((None, err)),
        }
        report
    }

    /// Every agent Postgres has a head for in this tenant, with its seq.
    pub(crate) async fn remote_heads(&self) -> Result<Vec<(AgentId, u64)>, ShadowError> {
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let found = heads(&mut tx).await?;
        Ok(found
            .into_iter()
            .map(|(key, head)| (AgentId::new(key.0), head.seq))
            .collect())
    }

    /// Compare `agent`'s record in Postgres with the local one: every
    /// entry both have must have the same seq and hash, and its body,
    /// opened, must decode to the very entry the local store holds.
    ///
    /// # Errors
    /// When either side can't be read.
    pub async fn verify_agent(&self, agent: AgentId) -> Result<Verification, ShadowError> {
        let local_head = self
            .blocking(move |store| store.get_head_seq(agent))
            .await?;
        let key = AgentKey(*agent.as_bytes());
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let remote_head = head(&mut tx, key).await?.seq;
        let mut found = Verification {
            agent,
            local_head,
            remote_head,
            matching: 0,
            first_mismatch: None,
        };
        let mut next = 1;
        while next <= local_head.min(remote_head) {
            let remote = scan(&mut tx, key, next, BATCH_ROWS).await?;
            let from = next;
            let local = self
                .blocking(move |store| store.scan_record(agent, from, BATCH))
                .await?;
            for (theirs, ours) in remote.iter().zip(&local) {
                if theirs.seq != ours.seq || !self.same(theirs, ours) {
                    found.first_mismatch = Some(ours.seq.min(theirs.seq));
                    return Ok(found);
                }
                found.matching += 1;
                next = ours.seq + 1;
            }
            if remote.is_empty() || local.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// Whether row `theirs` is entry `ours`: the same hash, and a body
    /// that opens and decodes to it.
    fn same(&self, theirs: &aura_db::RecordRow, ours: &RecordEntry) -> bool {
        if theirs.tx_hash != ours.tx.hash.as_bytes() {
            return false;
        }
        let Ok(plain) = self.cipher.open(&theirs.body) else {
            return false;
        };
        serde_json::from_slice::<RecordEntry>(&plain).is_ok_and(|entry| &entry == ours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(local_head: u64, remote_head: u64, first_mismatch: Option<u64>) -> Verification {
        Verification {
            agent: AgentId::new([1; 32]),
            local_head,
            remote_head,
            matching: 0,
            first_mismatch,
        }
    }

    #[test]
    fn each_finding_from_the_heads_and_the_first_mismatch() {
        for (local, remote, mismatch, want) in [
            (5, 5, None, Finding::Match),
            (0, 0, None, Finding::Match),
            (5, 3, None, Finding::Behind),
            (3, 5, None, Finding::Ahead),
            (5, 5, Some(2), Finding::Mismatch(2)),
            (3, 5, Some(1), Finding::Mismatch(1)),
        ] {
            assert_eq!(check(local, remote, mismatch).finding(), want);
        }
    }

    #[test]
    fn a_report_is_clean_only_with_matches_and_copies_behind() {
        let mut report = VerifyReport {
            checked: vec![check(5, 5, None), check(5, 2, None)],
            ..VerifyReport::default()
        };
        assert!(report.is_clean());
        report.checked.push(check(2, 5, None));
        assert!(!report.is_clean(), "ahead");
        report.checked.pop();
        report.only_in_postgres.push((AgentId::new([2; 32]), 4));
        assert!(!report.is_clean(), "only in Postgres");
        report.only_in_postgres.clear();
        report
            .failed
            .push((None, ShadowError::Task("stopped".to_string())));
        assert!(!report.is_clean(), "a failed read");
    }
}
