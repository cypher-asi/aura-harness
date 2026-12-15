//! GitHub reports CI on the PR head and, for a test merge, on a separate
//! synthetic commit. Never read a moving branch name for either snapshot.
//!
//! A [`CheckGate::Required`] read counts only the check runs and commit
//! statuses named, on either commit, and no check suite (a suite has no
//! name branch protection can require). A required check neither commit
//! reported is pending under its name, so the land step waits for it and
//! its pending limit applies.
//!
//! A [`CheckGate::All`] read counts suites too, but not a silent one
//! ([`SuiteState::silent`]): GitHub opens a suite on every commit for
//! every installed app, and an app that runs no check (render, cursor,
//! vercel on 2026-12-08) leaves its suite queued forever, which held
//! every landing until its step was cut off.
//!
//! One check on the target's tip, by name, is read in [`tip`].

use super::{ForgeError, GhForge, STATUS_CONTEXT};
use crate::forge::{CheckGate, RevisionChecks};
use chrono::{DateTime, Utc};
use serde::{de::DeserializeOwned, Deserialize};
use std::collections::{BTreeMap, BTreeSet};

/// How long an unfinished suite may have no check run before it is taken
/// for an app that never reports. A provider that does report creates
/// its first run within seconds of the suite.
const SILENT_SUITE_AFTER: chrono::Duration = chrono::Duration::minutes(2);

#[derive(Deserialize, PartialEq)]
struct Revision {
    base: Commit,
    head: Commit,
    state: String,
    merge_commit_sha: Option<String>,
}

impl Revision {
    fn finish(&self, after: &Self, checks: RevisionChecks) -> RevisionChecks {
        if after.head != self.head || after.base != self.base {
            RevisionChecks::HeadMoved
        } else if after.merge_commit_sha != self.merge_commit_sha {
            // The test merge changed while its CI pages were being read.
            RevisionChecks::Registering
        } else {
            checks
        }
    }
}

#[derive(Deserialize, PartialEq)]
struct Commit {
    sha: String,
}

#[derive(Deserialize)]
struct MergeCommit {
    parents: Vec<Commit>,
}

#[derive(Deserialize)]
struct Suites {
    total_count: usize,
    check_suites: Vec<SuiteState>,
}

#[derive(Deserialize)]
struct SuiteState {
    conclusion: Option<String>,
    id: u64,
    status: String,
    pull_requests: Vec<Pull>,
    #[serde(default)]
    app: Option<App>,
    #[serde(default)]
    latest_check_runs_count: Option<usize>,
    #[serde(default)]
    created_at: Option<String>,
}

#[derive(Deserialize)]
struct App {
    slug: String,
}

impl SuiteState {
    /// Unfinished, with no check run [`SILENT_SUITE_AFTER`] after GitHub
    /// opened it at `now`: an app that never reports. A suite missing
    /// either field is never silent.
    fn silent(&self, now: DateTime<Utc>) -> bool {
        self.status != "completed"
            && self.latest_check_runs_count == Some(0)
            && self
                .created_at
                .as_deref()
                .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
                .is_some_and(|at| now.signed_duration_since(at) >= SILENT_SUITE_AFTER)
    }

    fn name(&self) -> String {
        match &self.app {
            Some(app) => format!("check suite {} ({})", self.id, app.slug),
            None => format!("check suite {}", self.id),
        }
    }
}

#[derive(Deserialize)]
struct Runs {
    total_count: usize,
    check_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    id: u64,
    check_suite: Suite,
    name: String,
    status: String,
    conclusion: Option<String>,
    pull_requests: Vec<Pull>,
}

#[derive(Deserialize)]
struct Suite {
    id: u64,
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
}

#[derive(Deserialize)]
struct Statuses {
    total_count: usize,
    statuses: Vec<Status>,
}

#[derive(Deserialize)]
struct Status {
    context: String,
    state: String,
}

fn check_result(name: String, status: &str, conclusion: Option<&str>) -> RevisionChecks {
    if status != "completed" {
        return RevisionChecks::Pending(name);
    }
    match conclusion {
        Some("success" | "skipped" | "neutral") => RevisionChecks::Passed,
        other => RevisionChecks::failed(&name, other.unwrap_or("missing conclusion")),
    }
}

/// Which checks a read counts, and which of the required ones it saw.
struct Counted<'g> {
    gate: &'g CheckGate,
    seen: BTreeSet<String>,
}

impl<'g> Counted<'g> {
    fn new(gate: &'g CheckGate) -> Self {
        Self {
            gate,
            seen: BTreeSet::new(),
        }
    }

    /// Whether the check run or status `name` counts; a required one is
    /// marked seen.
    fn counts(&mut self, name: &str) -> bool {
        match self.gate {
            CheckGate::All => true,
            CheckGate::Required(names) => {
                let required = names.contains(name);
                if required {
                    self.seen.insert(name.to_string());
                }
                required
            }
        }
    }

    /// Whether check suites count: only when every check does.
    const fn counts_suites(&self) -> bool {
        matches!(self.gate, CheckGate::All)
    }

    /// The first required check neither commit reported, as still pending.
    fn missing(&self) -> Option<RevisionChecks> {
        let CheckGate::Required(names) = self.gate else {
            return None;
        };
        let name = names.iter().find(|name| !self.seen.contains(*name))?;
        Some(RevisionChecks::Pending(format!(
            "{name} (required, not reported yet)"
        )))
    }
}

fn incomplete() -> ForgeError {
    ForgeError::Unavailable("incomplete or changing GitHub CI snapshot".into())
}

// A larger or unstable snapshot is an error, never a partial success.
pub(super) const PAGE_SIZE: usize = 100;
pub(super) const MAX_PAGES: usize = 20;

fn observe(result: &mut RevisionChecks, check: RevisionChecks) {
    use RevisionChecks::{Empty, Failed, Passed, Pending};
    if matches!(
        (&result, &check),
        (_, Failed(_)) | (Empty | Passed, Pending(_)) | (Empty, Passed)
    ) {
        *result = check;
    }
}

impl GhForge {
    async fn pages<P: DeserializeOwned, T>(
        &self,
        endpoint: &str,
        parts: impl Fn(P) -> (usize, Vec<T>),
    ) -> Result<Vec<T>, ForgeError> {
        let mut records = Vec::new();
        let mut total = None;
        let sep = if endpoint.contains('?') { '&' } else { '?' };
        for page in 1..=MAX_PAGES {
            let path = format!("{endpoint}{sep}per_page={PAGE_SIZE}&page={page}");
            let (count, batch) = parts(self.get_ci(&path).await?);
            if count > PAGE_SIZE * MAX_PAGES
                || total.replace(count).is_some_and(|old| old != count)
                || batch.len() != PAGE_SIZE.min(count.saturating_sub(records.len()))
            {
                return Err(incomplete());
            }
            records.extend(batch);
            if records.len() == count {
                return Ok(records);
            }
        }
        Err(incomplete())
    }

    pub(super) async fn get_ci<T: DeserializeOwned>(&self, suffix: &str) -> Result<T, ForgeError> {
        let path = format!("repos/{}/{suffix}", self.slug);
        let args = ["api", "--method", "GET", &path, "--hostname", "github.com"];
        let json = self.gh(&args, None).await?;
        serde_json::from_str(&json)
            .map_err(|e| ForgeError::Failed(format!("invalid GitHub CI response: {e}")))
    }

    async fn open_revision(&self, number: u64) -> Result<Revision, ForgeError> {
        let pr: Revision = self.get_ci(&format!("pulls/{number}")).await?;
        if pr.state != "open" {
            // Retrying as HeadMoved could open a replacement PR.
            return Err(ForgeError::Failed(format!(
                "PR #{number} is no longer open"
            )));
        }
        Ok(pr)
    }

    /// [`Self::read_checks`] within the forge's time limit.
    pub(super) async fn read_checks_in_time(
        &self,
        number: u64,
        head: &str,
        base: &str,
        gate: &CheckGate,
    ) -> Result<RevisionChecks, ForgeError> {
        tokio::time::timeout(self.timeout, self.read_checks(number, head, base, gate))
            .await
            .map_err(|_| ForgeError::Unavailable("reading GitHub checks timed out".into()))?
    }

    async fn read_checks(
        &self,
        number: u64,
        head: &str,
        base: &str,
        gate: &CheckGate,
    ) -> Result<RevisionChecks, ForgeError> {
        let before = self.open_revision(number).await?;
        if before.head.sha != head || before.base.sha != base {
            return Ok(RevisionChecks::HeadMoved);
        }
        let Some(merge) = before.merge_commit_sha.as_deref() else {
            // GitHub calculates the test merge asynchronously. Don't mistake
            // a missing merge SHA for a merge with no CI.
            return Ok(RevisionChecks::Registering);
        };
        let mut result = RevisionChecks::Empty;
        let mut run_result = RevisionChecks::Empty;
        let mut counted = Counted::new(gate);
        let merge = (merge != head).then_some(merge);
        for sha in merge.into_iter().chain(std::iter::once(head)) {
            if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ForgeError::Failed("invalid GitHub commit SHA".into()));
            }
            if sha != head {
                // The merge ref can lag behind a push while GitHub is
                // regenerating it. Don't use results from its old parents.
                let commit: MergeCommit = self.get_ci(&format!("git/commits/{sha}")).await?;
                if !matches!(commit.parents.as_slice(), [base, tip] if base == &before.base && tip == &before.head)
                {
                    return Ok(RevisionChecks::Registering);
                }
            }
            let found = (&mut result, &mut run_result);
            self.collect_commit_checks(number, sha, &mut counted, found)
                .await?;
        }
        if let Some(missing) = counted.missing() {
            observe(&mut run_result, missing);
        }
        // A named job is more actionable than its suite, failed or pending:
        // the land step names the check it waits on.
        if matches!(
            (&result, &run_result),
            (RevisionChecks::Pending(_), RevisionChecks::Pending(_))
        ) {
            result = run_result;
        } else {
            observe(&mut result, run_result);
        }
        let after = self.open_revision(number).await?;
        Ok(before.finish(&after, result))
    }

    async fn collect_commit_checks(
        &self,
        number: u64,
        sha: &str,
        counted: &mut Counted<'_>,
        (result, run_result): (&mut RevisionChecks, &mut RevisionChecks),
    ) -> Result<(), ForgeError> {
        // A suite can be queued before its provider creates the first job.
        let suites = self
            .pages(&format!("commits/{sha}/check-suites"), |p: Suites| {
                (p.total_count, p.check_suites)
            })
            .await?;
        collect_suites(number, suites, counted, Utc::now(), result)?;
        // `latest` is GitHub's rerun filter. Independent suites can have
        // identically named jobs; a green one cannot cancel another's red.
        let runs = self
            .pages(
                &format!("commits/{sha}/check-runs?filter=latest"),
                |p: Runs| (p.total_count, p.check_runs),
            )
            .await?;
        let statuses = self
            .pages(&format!("commits/{sha}/status"), |p: Statuses| {
                (p.total_count, p.statuses)
            })
            .await?;
        collect_runs(Some(number), runs, counted, run_result)?;
        collect_statuses(statuses, counted, result)
    }
}

fn collect_suites(
    number: u64,
    suites: Vec<SuiteState>,
    counted: &Counted<'_>,
    now: DateTime<Utc>,
    result: &mut RevisionChecks,
) -> Result<(), ForgeError> {
    let mut ids = BTreeSet::new();
    for suite in suites {
        if !ids.insert(suite.id) {
            return Err(incomplete());
        }
        let applies = suite.pull_requests.is_empty()
            || suite.pull_requests.iter().any(|p| p.number == number);
        if !counted.counts_suites() || !applies {
            continue;
        }
        if suite.silent(now) {
            tracing::debug!(pr = number, suite = %suite.name(), "Ignoring a check suite with no check run");
            continue;
        }
        observe(
            result,
            check_result(suite.name(), &suite.status, suite.conclusion.as_deref()),
        );
    }
    Ok(())
}

/// The latest of each of `runs` that counts into `result`. With `number`,
/// a run for other PRs only doesn't count.
fn collect_runs(
    number: Option<u64>,
    runs: Vec<Run>,
    counted: &mut Counted<'_>,
    result: &mut RevisionChecks,
) -> Result<(), ForgeError> {
    let mut ids = BTreeSet::new();
    let mut latest = BTreeMap::new();
    for run in runs {
        if !ids.insert(run.id) {
            return Err(incomplete());
        }
        let other_prs = number.is_some_and(|number| {
            !run.pull_requests.is_empty() && !run.pull_requests.iter().any(|p| p.number == number)
        });
        if other_prs {
            continue;
        }
        if !counted.counts(&run.name) {
            continue;
        }
        let entry = latest
            .entry((run.check_suite.id, run.name.clone()))
            .or_insert(None::<Run>);
        if entry.as_ref().is_none_or(|old| old.id < run.id) {
            *entry = Some(run);
        }
    }
    for run in latest.into_values().flatten() {
        observe(
            result,
            check_result(run.name, &run.status, run.conclusion.as_deref()),
        );
    }
    Ok(())
}

fn collect_statuses(
    statuses: Vec<Status>,
    counted: &mut Counted<'_>,
    result: &mut RevisionChecks,
) -> Result<(), ForgeError> {
    // The combined status endpoint (singular /status) already selects the
    // newest status per case-insensitive context. Its overall state includes
    // the queue itself, so evaluate its individual statuses instead.
    let mut contexts = BTreeSet::new();
    for status in statuses {
        if !contexts.insert(status.context.to_ascii_lowercase()) {
            return Err(incomplete());
        }
        if status.context.eq_ignore_ascii_case(STATUS_CONTEXT) || !counted.counts(&status.context) {
            continue;
        }
        let check = match status.state.as_str() {
            "success" => RevisionChecks::Passed,
            "pending" => RevisionChecks::Pending(status.context),
            state => RevisionChecks::failed(&status.context, state),
        };
        observe(result, check);
    }
    Ok(())
}

mod tip;

#[cfg(test)]
mod tests;
