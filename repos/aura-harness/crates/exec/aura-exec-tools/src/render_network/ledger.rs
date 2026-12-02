//! The spend ledger: every job aura created on Render, who asked for it
//! and what it was estimated at and reported to cost. It holds the
//! month's limit, which Render itself doesn't have.
//!
//! ## Invariants
//!
//! - One lock ([`SpendLedger::lock`]) covers reading the month's total,
//!   the checks and the submit, so two agents can't both pass the
//!   month's limit with jobs that together go over it.
//! - A month counts each job at the larger of its estimate and its
//!   reported cost.
//! - A ledger file that can't be read refuses spending rather than
//!   starting empty, which would forget the month's spend.
//! - The file is written whole, to a temporary file then renamed, off
//!   the async threads; it is `0600` on Unix. It holds no secret.

use super::RenderError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{Mutex, MutexGuard};

/// The ledger's file name, in the integrations folder.
pub const LEDGER_FILE: &str = "render-network-ledger.json";

/// What time it is: the system's in the app, a fixed one in tests.
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> DateTime<Utc>;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// A clock stopped at one time.
#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

/// One job aura created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerRow {
    /// Render's job id
    pub job_id: String,
    /// The agent that created it (hex id), or `unknown`
    pub agent: String,
    /// `YYYY-MM`, UTC, when it was created
    pub month: String,
    /// When it was created
    pub created_at: DateTime<Utc>,
    /// Its estimate when submitted, in credits
    pub estimate_credits: f64,
    /// Its cost as Render last reported it, in credits
    #[serde(default)]
    pub cost_credits: Option<f64>,
    /// Whether the watchdog cancelled it
    #[serde(default)]
    pub cancelled_by_watchdog: bool,
}

impl LedgerRow {
    /// What it counts for in its month: the larger of estimate and cost.
    #[must_use]
    pub fn counted(&self) -> f64 {
        self.cost_credits.map_or(self.estimate_credits, |cost| {
            cost.max(self.estimate_credits)
        })
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LedgerFile {
    #[serde(default)]
    rows: Vec<LedgerRow>,
}

/// The ledger, in a file or (without one) in memory.
pub struct SpendLedger {
    path: Option<PathBuf>,
    clock: Arc<dyn Clock>,
    /// `None` until the file is read
    rows: Mutex<Option<Vec<LedgerRow>>>,
}

impl SpendLedger {
    /// A ledger in `path`, read on first use.
    #[must_use]
    pub fn at(path: PathBuf, clock: Arc<dyn Clock>) -> Self {
        Self {
            path: Some(path),
            clock,
            rows: Mutex::new(None),
        }
    }

    /// A ledger kept in memory only: for hubs without a data folder and
    /// for tests.
    #[must_use]
    pub fn in_memory(clock: Arc<dyn Clock>) -> Self {
        Self {
            path: None,
            clock,
            rows: Mutex::new(Some(Vec::new())),
        }
    }

    /// `YYYY-MM` of now, UTC.
    #[must_use]
    pub fn month(&self) -> String {
        self.clock.now().format("%Y-%m").to_string()
    }

    /// The ledger, locked: hold it from the checks through the submit.
    ///
    /// # Errors
    /// [`RenderError::Ledger`] when the file can't be read or parsed.
    pub async fn lock(&self) -> Result<LedgerGuard<'_>, RenderError> {
        let mut rows = self.rows.lock().await;
        if rows.is_none() {
            *rows = Some(self.load().await?);
        }
        Ok(LedgerGuard { ledger: self, rows })
    }

    /// Every row, read now.
    ///
    /// # Errors
    /// As [`Self::lock`].
    pub async fn rows(&self) -> Result<Vec<LedgerRow>, RenderError> {
        Ok(self.lock().await?.rows().to_vec())
    }

    async fn load(&self) -> Result<Vec<LedgerRow>, RenderError> {
        let Some(path) = self.path.clone() else {
            return Ok(Vec::new());
        };
        let read = {
            let path = path.clone();
            tokio::task::spawn_blocking(move || read_rows(&path)).await
        };
        read.map_err(|e| self.error(&e.to_string()))?
            .map_err(|reason| self.error(&reason))
    }

    async fn save(&self, rows: &[LedgerRow]) -> Result<(), RenderError> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let file = LedgerFile {
            rows: rows.to_vec(),
        };
        let json = serde_json::to_vec_pretty(&file).map_err(|e| self.error(&e.to_string()))?;
        tokio::task::spawn_blocking(move || write_atomically(&path, &json))
            .await
            .map_err(|e| self.error(&e.to_string()))?
            .map_err(|e| self.error(&format!("can't be written: {e}")))
    }

    fn error(&self, reason: &str) -> RenderError {
        RenderError::Ledger {
            path: self
                .path
                .as_ref()
                .map_or_else(|| "(memory)".to_string(), |p| p.display().to_string()),
            reason: reason.to_string(),
        }
    }
}

/// The locked ledger.
pub struct LedgerGuard<'a> {
    ledger: &'a SpendLedger,
    rows: MutexGuard<'a, Option<Vec<LedgerRow>>>,
}

impl LedgerGuard<'_> {
    /// Every row.
    #[must_use]
    pub fn rows(&self) -> &[LedgerRow] {
        self.rows.as_deref().unwrap_or_default()
    }

    /// What this month's jobs count for.
    #[must_use]
    pub fn month_total(&self) -> f64 {
        let month = self.ledger.month();
        self.rows()
            .iter()
            .filter(|row| row.month == month)
            .map(LedgerRow::counted)
            .sum()
    }

    /// The row of job `job_id`, if aura created it.
    #[must_use]
    pub fn row(&self, job_id: &str) -> Option<&LedgerRow> {
        self.rows().iter().find(|row| row.job_id == job_id)
    }

    /// Add job `job_id`, created by `agent` at an estimate of
    /// `estimate_credits`, and save. The row is kept in memory even
    /// when saving fails.
    ///
    /// # Errors
    /// The file can't be written.
    pub async fn record(
        &mut self,
        job_id: &str,
        agent: &str,
        estimate_credits: f64,
    ) -> Result<(), RenderError> {
        let now = self.ledger.clock.now();
        let row = LedgerRow {
            job_id: job_id.to_string(),
            agent: agent.to_string(),
            month: now.format("%Y-%m").to_string(),
            created_at: now,
            estimate_credits,
            cost_credits: None,
            cancelled_by_watchdog: false,
        };
        self.rows.get_or_insert_with(Vec::new).push(row);
        self.save().await
    }

    /// Note that job `job_id` has cost `cost` so far, and save when that
    /// changed its row. Jobs aura didn't create are left alone.
    ///
    /// # Errors
    /// The file can't be written.
    pub async fn set_cost(&mut self, job_id: &str, cost: f64) -> Result<(), RenderError> {
        let changed = self.change(job_id, |row| {
            let changed = row.cost_credits != Some(cost);
            row.cost_credits = Some(cost);
            changed
        });
        if changed {
            self.save().await?;
        }
        Ok(())
    }

    /// Note that the watchdog cancelled job `job_id`, and save.
    ///
    /// # Errors
    /// The file can't be written.
    pub async fn mark_cancelled(&mut self, job_id: &str) -> Result<(), RenderError> {
        if self.change(job_id, |row| {
            row.cancelled_by_watchdog = true;
            true
        }) {
            self.save().await?;
        }
        Ok(())
    }

    fn change(&mut self, job_id: &str, change: impl FnOnce(&mut LedgerRow) -> bool) -> bool {
        self.rows
            .as_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row.job_id == job_id))
            .is_some_and(change)
    }

    async fn save(&self) -> Result<(), RenderError> {
        self.ledger.save(self.rows()).await
    }
}

/// The rows in `path`; none when it doesn't exist yet.
fn read_rows(path: &Path) -> Result<Vec<LedgerRow>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<LedgerFile>(&bytes)
            .map(|file| file.rows)
            .map_err(|e| format!("can't be parsed: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("can't be read: {e}")),
    }
}

fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}
