//! [`ShadowSync::primary`]: the sync of `AURA_DB_MODE=primary`, in which
//! Postgres is the record's truth and the local store its write-ahead
//! buffer (`docs/postgres-migration.md` section 4). Each pass syncs as in
//! read mode, then says in a [`SyncStatus`] which agents this device may
//! write, whether the database answers and how much is waiting.
//!
//! [`ShadowSync::primary_check`] is the gate into the mode: the same
//! comparison `aura db verify` passes on.

use crate::{AgentReport, Finding, ReadOnly, ShadowError, ShadowSync, SyncStatus, VerifyReport};
use aura_core_types::AgentId;
use aura_db::DbError;
use aura_store_db::RocksStore;
use aura_store_record::{ReadStore, StoreError};

impl ShadowSync {
    /// This sync in primary mode: each [`Self::run`] pass is a
    /// [`Self::primary_pass`] keeping `status` up to date.
    #[must_use]
    pub fn primary(mut self, status: SyncStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// One primary pass: read Postgres's heads, sync every local agent,
    /// and set `status` from what happened. A database that doesn't
    /// answer is marked offline and the pending count recomputed from
    /// the local heads; no agent is made read-only for it.
    pub async fn primary_pass(&self, status: &SyncStatus) -> Vec<Result<AgentReport, ShadowError>> {
        let local = match self.blocking(local_heads).await {
            Ok(local) => local,
            Err(err) => return vec![Err(err)],
        };
        let remote = match self.remote_heads().await {
            Ok(remote) => remote,
            Err(err) => {
                went_offline(status);
                status.count_pending(&local);
                return vec![Err(err)];
            }
        };
        if status.set_online(true) {
            tracing::info!("Postgres answers; the primary sync is on");
        }
        status.seen_remote(&remote, &local);
        let mut reports = Vec::with_capacity(local.len());
        for &(agent, _) in &local {
            let report = match &self.checked {
                Some(checked) => self.sync_trusting(agent, checked).await,
                None => self.sync_agent(agent).await,
            };
            let offline = note(status, agent, &report);
            reports.push(report);
            if offline {
                break;
            }
        }
        status.count_pending(&local);
        reports
    }

    /// Compare every agent's copy, as `aura db verify` does.
    ///
    /// # Errors
    /// Why primary mode mustn't start, unless the report is clean.
    pub async fn primary_check(&self) -> Result<VerifyReport, String> {
        let report = self.verify_all().await;
        match refusal(&report) {
            None => Ok(report),
            Some(why) => Err(why),
        }
    }
}

/// Every local agent with a record, and its head.
fn local_heads(store: &RocksStore) -> Result<Vec<(AgentId, u64)>, StoreError> {
    store
        .agents_with_records()?
        .into_iter()
        .map(|agent| Ok((agent, store.get_head_seq(agent)?)))
        .collect()
}

fn went_offline(status: &SyncStatus) {
    if status.set_online(false) {
        tracing::warn!("Postgres doesn't answer; commits wait in the local store");
    }
}

/// Set `agent`'s state from its sync's `report`; returns whether the
/// database stopped answering.
fn note(status: &SyncStatus, agent: AgentId, report: &Result<AgentReport, ShadowError>) -> bool {
    let why = match report {
        Ok(report) => {
            status.synced(agent, report.remote_head);
            return false;
        }
        Err(ShadowError::Db(DbError::NotWriter { .. })) => ReadOnly::HeldElsewhere,
        Err(ShadowError::Ahead { local, remote, .. }) => ReadOnly::PostgresAhead {
            local: *local,
            remote: *remote,
        },
        Err(ShadowError::Diverged { seq, .. }) => ReadOnly::Diverged { seq: *seq },
        Err(ShadowError::Db(_)) => {
            went_offline(status);
            return true;
        }
        Err(_) => return false,
    };
    if status.read_only(agent).as_ref() != Some(&why) {
        tracing::warn!(%agent, %why, "the agent is read-only on this device");
    }
    status.refuse(agent, why);
    false
}

/// Why `report` doesn't let primary mode start, or `None` when it's clean.
fn refusal(report: &VerifyReport) -> Option<String> {
    if report.is_clean() {
        return None;
    }
    let count = |finding: fn(Finding) -> bool| {
        report
            .checked
            .iter()
            .filter(|check| finding(check.finding()))
            .count()
    };
    let mut parts = Vec::new();
    let differ = count(|found| matches!(found, Finding::Mismatch(_)));
    let ahead = count(|found| matches!(found, Finding::Ahead));
    for (n, what) in [
        (differ, "disagree with Postgres"),
        (ahead, "are behind Postgres here"),
        (report.only_in_postgres.len(), "are only in Postgres"),
    ] {
        if n > 0 {
            parts.push(format!("{n} agent(s) {what}"));
        }
    }
    if let Some((agent, err)) = report.failed.first() {
        let whose = agent.map_or_else(|| "the agent list".to_string(), |a| a.to_string());
        parts.push(format!(
            "{} read(s) failed, first {whose}: {err}",
            report.failed.len()
        ));
    }
    parts.extend(domain_parts(report));
    Some(format!("verify didn't pass: {}", parts.join("; ")))
}

/// The domains' part of the refusal: each with a bad row, and each that
/// couldn't be read.
fn domain_parts(report: &VerifyReport) -> Vec<String> {
    let mut parts: Vec<String> = report
        .domains
        .iter()
        .filter(|check| check.bad > 0)
        .map(|check| {
            let first = check.first_bad.as_deref().unwrap_or("?");
            format!(
                "the {} copy has {} bad row(s), first {first}",
                check.domain, check.bad
            )
        })
        .collect();
    parts.extend(
        report
            .domain_failures
            .iter()
            .map(|(domain, err)| format!("the {domain} store couldn't be compared: {err}")),
    );
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Verification;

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
    fn a_clean_report_lets_primary_start() {
        let report = VerifyReport {
            checked: vec![check(3, 3, None), check(5, 2, None)],
            ..VerifyReport::default()
        };
        assert_eq!(refusal(&report), None);
    }

    #[test]
    fn each_problem_is_counted_in_the_refusal() {
        let report = VerifyReport {
            checked: vec![check(3, 3, Some(2)), check(2, 4, None)],
            only_in_postgres: vec![(AgentId::new([2; 32]), 9)],
            failed: vec![(None, ShadowError::Task("stopped".to_string()))],
            domains: vec![crate::DomainCheck {
                domain: "registry",
                local_rows: 2,
                remote_rows: 2,
                matching: 1,
                to_sync: 0,
                bad: 1,
                first_bad: Some("agents/01".to_string()),
            }],
            domain_failures: vec![("projects", ShadowError::Task("gone".to_string()))],
        };
        let why = refusal(&report).unwrap();
        for part in [
            "1 agent(s) disagree",
            "1 agent(s) are behind Postgres",
            "1 agent(s) are only in Postgres",
            "1 read(s) failed, first the agent list: a local read stopped: stopped",
            "the registry copy has 1 bad row(s), first agents/01",
            "the projects store couldn't be compared: a local read stopped: gone",
        ] {
            assert!(why.contains(part), "{why}");
        }
    }
}
