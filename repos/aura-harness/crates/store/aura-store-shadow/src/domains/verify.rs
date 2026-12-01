//! [`ShadowSync::verify_domains`]: compare each domain's copy in Postgres
//! with its local rows, opening every row. Only reads, on both sides.

use super::sync::Digested;
use super::Domain;
use crate::{ShadowError, ShadowSync};
use aura_db::{keyed_rows, KeyedRow, Table, TenantTx};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

/// What [`ShadowSync::verify_domain`] found for one domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainCheck {
    pub domain: &'static str,
    pub local_rows: u64,
    pub remote_rows: u64,
    /// Rows both have, equal
    pub matching: u64,
    /// Rows the copy hasn't caught up on: not sent yet, or changed or
    /// deleted locally since. Each copied row is still what it says.
    pub to_sync: u64,
    /// Rows in Postgres that aren't what their digest says: they don't
    /// open with this device's key, or open to another value
    pub bad: u64,
    /// The first bad row, as `table/key-in-hex`
    pub first_bad: Option<String>,
}

/// How a domain's copy stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainFinding {
    /// Every row equal.
    Match,
    /// Correct, not caught up yet: not a mismatch.
    Behind,
    /// Some row isn't what it says.
    Bad,
}

impl DomainCheck {
    /// How the copy stands; a bad row outranks being behind.
    #[must_use]
    pub const fn finding(&self) -> DomainFinding {
        if self.bad > 0 {
            DomainFinding::Bad
        } else if self.to_sync > 0 {
            DomainFinding::Behind
        } else {
            DomainFinding::Match
        }
    }
}

impl ShadowSync {
    /// Compare every domain of [`Self::with_domains`]; one's failure
    /// doesn't stop the others.
    pub async fn verify_domains(&self) -> Vec<Result<DomainCheck, (&'static str, ShadowError)>> {
        let mut checks = Vec::with_capacity(self.domains.len());
        for domain in &self.domains {
            let name = domain.name();
            checks.push(
                self.verify_domain(Arc::clone(domain))
                    .await
                    .map_err(|err| (name, err)),
            );
        }
        checks
    }

    /// Compare `domain`'s rows in Postgres with the local ones: a row
    /// both have matches when its digest and opened body are the local
    /// row's; any other copied row must open to a body its digest names.
    ///
    /// # Errors
    /// When either side can't be read.
    pub async fn verify_domain(&self, domain: Arc<dyn Domain>) -> Result<DomainCheck, ShadowError> {
        let name = domain.name();
        let tables = domain.tables();
        let local = self.domain_rows(Arc::clone(&domain)).await?;
        let mut check = DomainCheck {
            domain: name,
            local_rows: 0,
            remote_rows: 0,
            matching: 0,
            to_sync: 0,
            bad: 0,
            first_bad: None,
        };
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        for &table in tables {
            let remote = keyed_rows(&mut tx, self.writer, table).await?;
            let rows = local.get(&table).map_or(&[][..], Vec::as_slice);
            self.compare(&mut check, table, rows, remote);
        }
        self.verify_blobs(&mut check, domain.as_ref(), &local, &mut tx)
            .await?;
        Ok(check)
    }

    fn compare(
        &self,
        check: &mut DomainCheck,
        table: Table,
        local: &[Digested],
        remote: Vec<KeyedRow>,
    ) {
        check.local_rows += count(local.len());
        check.remote_rows += count(remote.len());
        let mut theirs: HashMap<Vec<u8>, KeyedRow> = remote
            .into_iter()
            .map(|row| (row.key.clone(), row))
            .collect();
        for ours in local {
            match theirs.remove(&ours.key) {
                None => check.to_sync += 1,
                Some(row) if row.digest == ours.digest => {
                    if self.opens_to(&row, &ours.plain) {
                        check.matching += 1;
                    } else {
                        note_bad(check, table, &row.key);
                    }
                }
                Some(row) => self.stale_or_bad(check, table, &row),
            }
        }
        for row in theirs.into_values() {
            self.stale_or_bad(check, table, &row);
        }
    }

    /// A copied row the local store doesn't hold as it is: behind if it
    /// opens to the value its digest names, else bad.
    fn stale_or_bad(&self, check: &mut DomainCheck, table: Table, row: &KeyedRow) {
        let consistent = self
            .cipher
            .open(&row.body)
            .is_ok_and(|plain| self.cipher.digest(&plain).as_slice() == row.digest.as_slice());
        if consistent {
            check.to_sync += 1;
        } else {
            note_bad(check, table, &row.key);
        }
    }

    fn opens_to(&self, row: &KeyedRow, plain: &[u8]) -> bool {
        self.cipher
            .open(&row.body)
            .is_ok_and(|opened| opened == plain)
    }
}

fn note_bad(check: &mut DomainCheck, table: Table, key: &[u8]) {
    check.bad += 1;
    if check.first_bad.is_none() {
        let mut named = format!("{}/", table.name());
        for byte in key {
            let _ = write!(named, "{byte:02x}");
        }
        check.first_bad = Some(named);
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(to_sync: u64, bad: u64) -> DomainCheck {
        DomainCheck {
            domain: "registry",
            local_rows: 3,
            remote_rows: 3,
            matching: 3 - to_sync.min(3),
            to_sync,
            bad,
            first_bad: None,
        }
    }

    #[test]
    fn a_bad_row_outranks_being_behind() {
        assert_eq!(check(0, 0).finding(), DomainFinding::Match);
        assert_eq!(check(2, 0).finding(), DomainFinding::Behind);
        assert_eq!(check(2, 1).finding(), DomainFinding::Bad);
    }

    #[test]
    fn the_first_bad_row_is_named_by_table_and_key() {
        let mut found = check(0, 0);
        note_bad(
            &mut found,
            crate::domains::stores::registry::PROJECTS,
            b"p1",
        );
        note_bad(&mut found, crate::domains::stores::registry::AGENTS, b"a");
        assert_eq!(found.bad, 2);
        assert_eq!(found.first_bad.as_deref(), Some("projects/7031"));
    }
}
