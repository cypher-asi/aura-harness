//! `aura db check`: connect to `DATABASE_URL`, run `SELECT version()`,
//! and print it. Only the redacted target is printed, never the user or
//! password. `aura db migrate` applies the schema; `aura db verify`
//! compares the copy in Postgres with the local store.

use crate::cli::{DbCommand, DbSubcommand};
use aura_app::db_verify::{DomainCheck, DomainFinding, Finding, VerifyReport};
use aura_core_types::AgentId;
use std::fmt::Write as _;
use std::path::PathBuf;

/// What `aura db check` says when no database is set.
pub(crate) const NOT_CONFIGURED: &str = "No database is set: DATABASE_URL is empty.

Put it in ~/.aura/.env (chmod 600), or in this repo's .env for development;
both are gitignored. For example:

  PlanetScale:  DATABASE_URL=postgresql://<user>:<password>@<host>.<region>.psdb.cloud:5432/<database>?sslmode=verify-full
  Local:        DATABASE_URL=postgres://aura:aura@127.0.0.1:5432/aura
                (docker compose -f repos/aura-db/dev-postgres/compose.yaml up -d)";

/// What `aura db check` warns of a role that skips row-level security.
pub(crate) const BYPASSES_RLS: &str = "Warning: this role is a superuser or has BYPASSRLS, so \
     row-level security doesn't apply to it; tenancy rests on aura's own scoping. \
     Connect as an ordinary role (docs/postgres-migration.md, section 2.5).";

/// Run `aura db`.
///
/// # Errors
/// No database is set, it can't be reached, or the check fails.
pub async fn cmd_db(command: DbCommand) -> anyhow::Result<()> {
    match command.action {
        DbSubcommand::Check => check().await,
        DbSubcommand::Migrate => migrate().await,
        DbSubcommand::Verify { dir } => verify(dir).await,
    }
}

/// The data directory: `dir`, else `AURA_DATA_DIR`, else `./aura_data`,
/// as the app picks it.
fn data_dir(dir: Option<PathBuf>) -> PathBuf {
    dir.or_else(|| std::env::var_os("AURA_DATA_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("./aura_data"))
}

async fn verify(dir: Option<PathBuf>) -> anyhow::Result<()> {
    let config = config()?;
    let data_dir = data_dir(dir);
    println!("Database: {}", config.url.redacted());
    println!("Local store: {}", data_dir.join("db").display());
    let report = aura_app::db_verify::verify(&data_dir, &config).await?;
    print!("{}", render(&report));
    if !report.is_clean() {
        anyhow::bail!("the copy in Postgres doesn't match the local store");
    }
    Ok(())
}

/// One line per agent, by its full id, then a summary.
fn render(report: &VerifyReport) -> String {
    let mut out = String::new();
    let mut counts = [0_usize; 4];
    for check in &report.checked {
        let (agent, local, remote) = (check.agent, check.local_head, check.remote_head);
        let (slot, line) = match check.finding() {
            Finding::Match => (0, format!("match, {local} entries")),
            Finding::Behind => (
                1,
                format!("behind: Postgres has {remote} of {local} entries (not synced yet)"),
            ),
            Finding::Mismatch(seq) => (
                2,
                format!(
                    "MISMATCH at entry {seq} ({} agree before it)",
                    check.matching
                ),
            ),
            Finding::Ahead => (
                3,
                format!("AHEAD: Postgres has {remote} entries, the local store {local}"),
            ),
        };
        counts[slot] += 1;
        let _ = writeln!(out, "{}  {line}", agent.to_hex());
    }
    for (agent, head) in &report.only_in_postgres {
        let _ = writeln!(out, "{}  ONLY IN POSTGRES: {head} entries", agent.to_hex());
    }
    for (agent, err) in &report.failed {
        let who = agent
            .as_ref()
            .map_or_else(|| "the agent list".to_string(), AgentId::to_hex);
        let _ = writeln!(out, "{who}  COULD NOT READ: {err}");
    }
    let [matching, behind, mismatched, ahead] = counts;
    let _ = writeln!(
        out,
        "{} agents: {matching} match, {behind} behind, {mismatched} mismatched, {ahead} ahead, \
         {} only in Postgres, {} unreadable",
        report.checked.len() + report.only_in_postgres.len(),
        report.only_in_postgres.len(),
        report.failed.len(),
    );
    render_domains(&mut out, report);
    out
}

/// One line per store besides the record, then a summary, when any.
fn render_domains(out: &mut String, report: &VerifyReport) {
    if report.domains.is_empty() && report.domain_failures.is_empty() {
        return;
    }
    let mut counts = [0_usize; 3];
    for check in &report.domains {
        let (slot, line) = domain_line(check);
        counts[slot] += 1;
        let _ = writeln!(out, "{}  {line}", check.domain);
    }
    for (domain, err) in &report.domain_failures {
        let _ = writeln!(out, "{domain}  COULD NOT READ: {err}");
    }
    let [matching, behind, bad] = counts;
    let _ = writeln!(
        out,
        "{} stores: {matching} match, {behind} behind, {bad} with bad rows, {} unreadable",
        report.domains.len() + report.domain_failures.len(),
        report.domain_failures.len(),
    );
}

fn domain_line(check: &DomainCheck) -> (usize, String) {
    let rows = check.local_rows;
    match check.finding() {
        DomainFinding::Match => (0, format!("match, {rows} rows")),
        DomainFinding::Behind => (
            1,
            format!(
                "behind: {} of {rows} rows to sync (not synced yet)",
                check.to_sync
            ),
        ),
        DomainFinding::Bad => (
            2,
            format!(
                "BAD ROWS: {} in Postgres aren't what they say, first {}",
                check.bad,
                check.first_bad.as_deref().unwrap_or("?")
            ),
        ),
    }
}

/// The database's config, or why there is none. `DATABASE_URL` is held
/// by aura-config, out of the environment commands inherit.
fn config() -> anyhow::Result<aura_db::DbConfig> {
    match aura_db::DbConfig::from_lookup(aura_config::env_file::var)? {
        Some(config) => Ok(config),
        None => anyhow::bail!("{NOT_CONFIGURED}"),
    }
}

async fn migrate() -> anyhow::Result<()> {
    let config = config()?;
    println!("Database: {}", config.url.redacted());
    let pool = aura_db::connect(&config).await?;
    let version = aura_db::migrate(&pool).await;
    pool.close().await;
    println!("Schema at migration {}", version?);
    Ok(())
}

async fn check() -> anyhow::Result<()> {
    let config = config()?;
    println!("Database: {}", config.url.redacted());
    let pool = aura_db::connect(&config).await?;
    let info = aura_db::check(&pool, &config).await;
    pool.close().await;
    let info = info?;
    println!("Connected in {} ms", info.round_trip.as_millis());
    println!("{}", info.version);
    if info.bypasses_rls {
        println!("{BYPASSES_RLS}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_app::db_verify::Verification;

    fn check(byte: u8, local_head: u64, remote_head: u64, mismatch: Option<u64>) -> Verification {
        Verification {
            agent: AgentId::new([byte; 32]),
            local_head,
            remote_head,
            matching: mismatch.map_or(local_head.min(remote_head), |seq| seq - 1),
            first_mismatch: mismatch,
        }
    }

    #[test]
    fn the_report_has_a_line_per_agent_and_a_summary() {
        let report = VerifyReport {
            checked: vec![
                check(1, 5, 5, None),
                check(2, 9, 4, None),
                check(3, 6, 6, Some(3)),
                check(4, 2, 7, None),
            ],
            only_in_postgres: vec![(AgentId::new([5; 32]), 8)],
            ..VerifyReport::default()
        };
        let text = render(&report);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 6, "{text}");
        assert!(lines[0].starts_with(&"01".repeat(32)), "{text}");
        assert!(lines[0].ends_with("match, 5 entries"), "{text}");
        assert!(lines[1].contains("behind: Postgres has 4 of 9"), "{text}");
        assert!(lines[2].contains("MISMATCH at entry 3 (2 agree"), "{text}");
        assert!(lines[3].contains("AHEAD: Postgres has 7"), "{text}");
        assert!(lines[4].contains("ONLY IN POSTGRES: 8 entries"), "{text}");
        assert_eq!(
            lines[5],
            "5 agents: 1 match, 1 behind, 1 mismatched, 1 ahead, 1 only in Postgres, 0 unreadable"
        );
    }

    fn store(domain: &'static str, to_sync: u64, bad: u64) -> DomainCheck {
        DomainCheck {
            domain,
            local_rows: 4,
            remote_rows: 4,
            matching: 4 - to_sync - bad,
            to_sync,
            bad,
            first_bad: (bad > 0).then(|| "agents/01".to_string()),
        }
    }

    #[test]
    fn the_stores_get_a_line_each_and_a_summary() {
        let report = VerifyReport {
            domains: vec![
                store("registry", 0, 0),
                store("settings", 2, 0),
                store("x", 0, 1),
            ],
            ..VerifyReport::default()
        };
        let text = render(&report);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert_eq!(lines[1], "registry  match, 4 rows");
        assert_eq!(
            lines[2],
            "settings  behind: 2 of 4 rows to sync (not synced yet)"
        );
        assert!(lines[3].contains("BAD ROWS: 1 in Postgres"), "{text}");
        assert!(lines[3].ends_with("first agents/01"), "{text}");
        assert_eq!(
            lines[4],
            "3 stores: 1 match, 1 behind, 1 with bad rows, 0 unreadable"
        );
    }

    #[test]
    fn without_stores_there_is_no_store_summary() {
        let text = render(&VerifyReport::default());
        assert!(!text.contains("stores:"), "{text}");
    }

    #[test]
    fn the_data_dir_is_the_flag_first() {
        let flag = PathBuf::from("/tmp/elsewhere");
        assert_eq!(data_dir(Some(flag.clone())), flag);
    }

    #[test]
    fn the_unset_message_says_where_the_url_goes_and_both_forms() {
        for needle in [
            "~/.aura/.env",
            ".env",
            "psdb.cloud",
            "127.0.0.1:5432",
            "dev-postgres",
        ] {
            assert!(NOT_CONFIGURED.contains(needle), "{needle}");
        }
    }
}
