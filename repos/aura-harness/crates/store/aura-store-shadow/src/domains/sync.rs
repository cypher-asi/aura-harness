//! [`ShadowSync::sync_domains`]: send each domain's changed rows.

use super::{Domain, LocalRow};
use crate::{ShadowError, ShadowSync};
use aura_db::{delete_keyed, keyed_digests, keyed_rows, put_keyed, KeyedRow, Table, TenantTx};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// What one domain's sync did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainReport {
    pub domain: &'static str,
    /// Rows the domain has locally
    pub rows: u64,
    /// Rows sent: new, or changed since the last pass
    pub sent: u64,
    /// Rows deleted from the copy: gone locally
    pub deleted: u64,
}

impl ShadowSync {
    /// Sync every domain of [`Self::with_domains`]; one's failure doesn't
    /// stop the others.
    pub async fn sync_domains(&self) -> Vec<Result<DomainReport, ShadowError>> {
        self.each_domain(Pass::Digests).await
    }

    /// [`Self::sync_domains`], also opening every copied row and sending
    /// again each that isn't the local row: puts right a copy damaged in
    /// Postgres, which a pass by digests can't see. The first pass of
    /// [`Self::run`] is one, and so is the pass before primary's check.
    pub async fn repair_domains(&self) -> Vec<Result<DomainReport, ShadowError>> {
        self.each_domain(Pass::Bodies).await
    }

    async fn each_domain(&self, pass: Pass) -> Vec<Result<DomainReport, ShadowError>> {
        let mut reports = Vec::with_capacity(self.domains.len());
        for domain in &self.domains {
            reports.push(self.domain_pass(Arc::clone(domain), pass).await);
        }
        reports
    }

    /// Send `domain`'s rows that Postgres doesn't have as they are, and
    /// delete the ones gone locally: one transaction for the domain.
    ///
    /// # Errors
    /// [`ShadowError::Domain`] when the local rows can't be read or
    /// sealed; [`ShadowError::Db`] when Postgres fails, and then nothing
    /// of the pass lands.
    pub async fn sync_domain(&self, domain: Arc<dyn Domain>) -> Result<DomainReport, ShadowError> {
        self.domain_pass(domain, Pass::Digests).await
    }

    async fn domain_pass(
        &self,
        domain: Arc<dyn Domain>,
        pass: Pass,
    ) -> Result<DomainReport, ShadowError> {
        let name = domain.name();
        let tables = domain.tables();
        let local = self.domain_rows(Arc::clone(&domain)).await?;
        let mut report = DomainReport {
            domain: name,
            rows: count(local.values().map(Vec::len).sum()),
            sent: 0,
            deleted: 0,
        };
        let repair = matches!(pass, Pass::Bodies);
        report.sent += self.send_blobs(domain.as_ref(), &local, repair).await?;
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        for &table in tables {
            let rows = local.get(&table).map_or(&[][..], Vec::as_slice);
            let (sent, deleted) = self.sync_table(&mut tx, name, table, rows, pass).await?;
            report.sent += sent;
            report.deleted += deleted;
        }
        tx.commit().await?;
        report.deleted += self.prune_blobs(domain.as_ref(), &local).await?;
        Ok(report)
    }

    /// One table's pass in `tx`: what was sent and deleted.
    async fn sync_table(
        &self,
        tx: &mut TenantTx,
        domain: &'static str,
        table: Table,
        rows: &[Digested],
        pass: Pass,
    ) -> Result<(u64, u64), ShadowError> {
        let remote = self.remote_state(tx, table, pass).await?;
        let mut changed = Vec::new();
        for row in rows {
            let current = remote.get(&row.key).is_some_and(|theirs| match theirs {
                Remote::Digest(digest) => *digest == row.digest,
                Remote::Row(theirs) => {
                    theirs.digest == row.digest
                        && self.cipher.open(&theirs.body).is_ok_and(|p| p == row.plain)
                }
            });
            if !current {
                changed.push(self.sealed(domain, row)?);
            }
        }
        let gone: Vec<Vec<u8>> = {
            let here: std::collections::HashSet<&[u8]> =
                rows.iter().map(|row| row.key.as_slice()).collect();
            remote
                .into_keys()
                .filter(|key| !here.contains(key.as_slice()))
                .collect()
        };
        put_keyed(tx, self.writer, table, &changed).await?;
        delete_keyed(tx, self.writer, table, &gone).await?;
        Ok((count(changed.len()), count(gone.len())))
    }

    /// What Postgres has of `table`: digests, or whole rows to open.
    async fn remote_state(
        &self,
        tx: &mut TenantTx,
        table: Table,
        pass: Pass,
    ) -> Result<HashMap<Vec<u8>, Remote>, ShadowError> {
        Ok(match pass {
            Pass::Digests => keyed_digests(tx, self.writer, table)
                .await?
                .into_iter()
                .map(|(key, digest)| (key, Remote::Digest(digest)))
                .collect(),
            Pass::Bodies => keyed_rows(tx, self.writer, table)
                .await?
                .into_iter()
                .map(|row| (row.key.clone(), Remote::Row(row)))
                .collect(),
        })
    }

    /// `domain`'s local rows by table, each with its digest, read on the
    /// blocking pool.
    pub(crate) async fn domain_rows(
        &self,
        domain: Arc<dyn Domain>,
    ) -> Result<BTreeMap<Table, Vec<Digested>>, ShadowError> {
        let name = domain.name();
        let cipher = Arc::clone(&self.cipher);
        tokio::task::spawn_blocking(move || {
            let rows = domain
                .rows()
                .map_err(|why| ShadowError::Domain { domain: name, why })?;
            Ok(by_table(rows, |plain| cipher.digest(plain)))
        })
        .await
        .map_err(|e| ShadowError::Task(e.to_string()))?
    }

    fn sealed(&self, domain: &'static str, row: &Digested) -> Result<KeyedRow, ShadowError> {
        let body = self
            .cipher
            .seal(&row.plain)
            .map_err(|e| ShadowError::Domain {
                domain,
                why: format!("sealing a row: {e}"),
            })?;
        Ok(KeyedRow {
            key: row.key.clone(),
            digest: row.digest.to_vec(),
            body,
        })
    }
}

/// How much of the copy a pass compares.
#[derive(Debug, Clone, Copy)]
enum Pass {
    /// Digests only: cheap, every pass
    Digests,
    /// Every row opened too
    Bodies,
}

/// A copied row as a pass reads it.
enum Remote {
    Digest(Vec<u8>),
    Row(KeyedRow),
}

/// A local row with the digest of its plain body.
#[derive(Debug, Clone)]
pub(crate) struct Digested {
    pub key: Vec<u8>,
    pub plain: Vec<u8>,
    pub digest: Vec<u8>,
}

/// `rows` grouped by table, each digested with `digest`. A key listed
/// twice keeps its last row.
fn by_table(
    rows: Vec<LocalRow>,
    digest: impl Fn(&[u8]) -> [u8; 32],
) -> BTreeMap<Table, Vec<Digested>> {
    let mut keyed: BTreeMap<Table, BTreeMap<Vec<u8>, Vec<u8>>> = BTreeMap::new();
    for row in rows {
        keyed
            .entry(row.table)
            .or_default()
            .insert(row.key, row.plain);
    }
    keyed
        .into_iter()
        .map(|(table, rows)| {
            let rows = rows
                .into_iter()
                .map(|(key, plain)| Digested {
                    digest: digest(&plain).to_vec(),
                    key,
                    plain,
                })
                .collect();
            (table, rows)
        })
        .collect()
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(table: Table, key: &str, plain: &str) -> LocalRow {
        LocalRow {
            table,
            key: key.as_bytes().to_vec(),
            plain: plain.as_bytes().to_vec(),
        }
    }

    #[test]
    fn rows_are_grouped_by_table_in_key_order_and_the_last_of_a_key_wins() {
        let grouped = by_table(
            vec![
                row(crate::domains::stores::registry::PROJECTS, "p", "1"),
                row(crate::domains::stores::registry::AGENTS, "b", "1"),
                row(crate::domains::stores::registry::AGENTS, "a", "1"),
                row(crate::domains::stores::registry::AGENTS, "b", "2"),
            ],
            |plain| [plain[0]; 32],
        );
        let agents: Vec<(&[u8], &[u8])> = grouped[&crate::domains::stores::registry::AGENTS]
            .iter()
            .map(|row| (row.key.as_slice(), row.plain.as_slice()))
            .collect();
        assert_eq!(agents, [(&b"a"[..], &b"1"[..]), (b"b", b"2")]);
        assert_eq!(
            grouped[&crate::domains::stores::registry::PROJECTS][0].digest,
            vec![b'1'; 32]
        );
        assert_eq!(grouped.len(), 2);
    }
}
