//! What is known of each linked plan account's usage, so new work goes to
//! the account with the most left ([`PlanBook::rank`]).
//!
//! Readings come from the usage headers of the calls an account served,
//! limits from the calls it refused. The book is kept in memory and,
//! given a file (`AURA_HOME/plan_status.json`), shared through it with
//! every Aura process on the machine and kept across restarts: an account
//! one process saw run out is passed over by the others too. The file
//! holds no secrets: link ids, usage fractions and times.
//!
//! ## Invariants
//!
//! - An account limited for the model, or cooling down after its sign-in
//!   failed, ranks after every other; among those, the soonest back first.
//! - A conversation stays on its account, keeping its prompt cache warm,
//!   while that account is not held back and is below [`SWITCH_AT`] of
//!   every window that limits the model, or no other account is.
//! - Of two processes' word on one account, the newer wins.

use aura_core_auth::PlanAccount;
use aura_core_types::PlanUsage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;
use tracing::warn;

/// The share of a window from which a conversation moves to an account
/// with more left.
pub const SWITCH_AT: f64 = 0.95;

/// How long a conversation keeps its account after its last call. Past
/// it, its prompt cache is cold anyway.
const STICKY_SECS: u64 = 60 * 60;

/// Most conversations whose account is remembered.
const MAX_STICKY: usize = 512;

/// The longest between two writes of readings; limits are written at once.
const WRITE_EVERY_SECS: u64 = 30;

/// Accounts not heard of for this long are dropped from the file.
const FORGET_AFTER_SECS: u64 = 30 * 24 * 60 * 60;

const FILE_VERSION: u32 = 1;

/// Model families a usage window can be scoped to (`7d_opus`).
const MODEL_SCOPES: [&str; 3] = ["opus", "sonnet", "haiku"];

/// Whether usage `window` limits calls to `model`: a window scoped to a
/// model family (`7d_opus`) limits only that family's models.
#[must_use]
pub fn limits_model(window: &str, model: &str) -> bool {
    model_scope(window).is_none_or(|scope| model.to_ascii_lowercase().contains(scope))
}

/// The model family usage `window` is scoped to (`opus` for `7d_opus`).
fn model_scope(window: &str) -> Option<&str> {
    let (_, scope) = window.split_once('_')?;
    MODEL_SCOPES.contains(&scope).then_some(scope)
}

/// A usage window's last reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowReading {
    /// The window: `5h`, `7d`, `7d_opus`, ...
    pub window: String,
    /// Fraction of its limit used.
    pub used: f64,
    /// When it resets, in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
}

/// A limit the provider refused calls for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// The window that ran out; `None` when the provider did not say,
    /// which holds back every model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// When it resets, in Unix seconds.
    pub until: u64,
}

impl Limit {
    fn holds(&self, model: &str, now: u64) -> bool {
        self.until > now
            && self
                .window
                .as_deref()
                .is_none_or(|window| limits_model(window, model))
    }
}

/// What is known of one account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountStatus {
    /// Each usage window's last reading.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<WindowReading>,
    /// Limits that ran out, until they reset.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<Limit>,
    /// When this was last heard of, in Unix seconds.
    #[serde(default)]
    pub seen_at: u64,
}

impl AccountStatus {
    /// The limit holding `model` off this account at `now`; of several,
    /// the one lasting longest.
    #[must_use]
    pub fn limit_for(&self, model: &str, now: u64) -> Option<&Limit> {
        self.limits
            .iter()
            .filter(|limit| limit.holds(model, now))
            .max_by_key(|limit| limit.until)
    }

    /// The most used window that limits `model` at `now`; a window past
    /// its reset counts as unused.
    #[must_use]
    pub fn binding(&self, model: &str, now: u64) -> Option<&WindowReading> {
        self.windows
            .iter()
            .filter(|w| limits_model(&w.window, model))
            .filter(|w| w.resets_at.is_none_or(|at| at > now))
            .max_by(|a, b| a.used.total_cmp(&b.used))
    }

    /// How much of its most used window that limits `model` is used, 0
    /// when nothing is known.
    #[must_use]
    pub fn pressure(&self, model: &str, now: u64) -> f64 {
        self.binding(model, now).map_or(0.0, |w| w.used)
    }
}

/// Why an account is passed over for a model.
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    /// It reached this limit.
    Limit(Limit),
    /// Its sign-in failed a moment ago.
    SignIn,
    /// It is at [`SWITCH_AT`] or more of this window.
    Near(String),
}

#[derive(Default, Serialize, Deserialize)]
struct BookFile {
    version: u32,
    #[serde(default)]
    accounts: BTreeMap<String, AccountStatus>,
}

#[derive(Default)]
struct Inner {
    accounts: BTreeMap<String, AccountStatus>,
    /// Until when each account whose sign-in failed is passed over, in
    /// Unix seconds. This process's own: a sign-in is the machine's.
    cooling: HashMap<String, u64>,
    /// Each conversation's account and when it last served it.
    sticky: HashMap<String, (String, u64)>,
    /// The file as this book last read or wrote it.
    file_stamp: Option<Stamp>,
    written_at: u64,
}

/// What tells one write of the file from another. Every write renames a
/// new file over it, so its inode changes even when its modification time
/// does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
    inode: u64,
}

/// The usage status of every linked plan account, by link id.
#[derive(Default)]
pub struct PlanBook {
    file: Option<PathBuf>,
    inner: Mutex<Inner>,
}

impl PlanBook {
    /// A book kept in memory only.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// A book shared through `file` (created when first written).
    #[must_use]
    pub fn at(file: impl Into<PathBuf>) -> Self {
        Self {
            file: Some(file.into()),
            inner: Mutex::default(),
        }
    }

    /// `accounts` in the order to try them for `model`: the conversation
    /// `affinity`'s account first while it suits, then the rest by most
    /// left, then the held-back ones by soonest back. Ties go to the
    /// account whose most used window resets first, then to link order.
    #[must_use]
    pub fn rank(
        &self,
        accounts: &[PlanAccount],
        model: &str,
        affinity: Option<&str>,
        now: u64,
    ) -> Vec<PlanAccount> {
        let inner = self.fresh();
        let mut ready: Vec<(f64, u64, usize)> = Vec::new();
        let mut held: Vec<(u64, usize)> = Vec::new();
        for (i, account) in accounts.iter().enumerate() {
            let status = inner.accounts.get(&account.id);
            let limited = status
                .and_then(|s| s.limit_for(model, now))
                .map(|limit| limit.until);
            let cooling = inner
                .cooling
                .get(&account.id)
                .copied()
                .filter(|until| *until > now);
            if let Some(back) = limited.max(cooling) {
                held.push((back, i));
                continue;
            }
            let binding = status.and_then(|s| s.binding(model, now));
            let pressure = binding.map_or(0.0, |w| w.used);
            let resets = binding.and_then(|w| w.resets_at).unwrap_or(u64::MAX);
            ready.push((pressure, resets, i));
        }
        ready.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        held.sort_unstable();
        if let Some(own) = affinity.and_then(|key| sticky_of(&inner, key, now)) {
            let best_other = ready
                .iter()
                .find(|r| accounts[r.2].id != own)
                .map_or(f64::INFINITY, |r| r.0);
            let at = ready.iter().position(|r| accounts[r.2].id == own);
            if let Some(at) = at.filter(|at| ready[*at].0 < SWITCH_AT || best_other >= SWITCH_AT) {
                let own = ready.remove(at);
                ready.insert(0, own);
            }
        }
        ready
            .iter()
            .map(|r| r.2)
            .chain(held.iter().map(|h| h.1))
            .map(|i| accounts[i].clone())
            .collect()
    }

    /// The account conversation `affinity` is on, if it was served in the
    /// last hour.
    #[must_use]
    pub fn sticky(&self, affinity: &str, now: u64) -> Option<String> {
        sticky_of(&self.lock(), affinity, now)
    }

    /// Why `account` would be passed over for `model` at `now`, if it
    /// would.
    #[must_use]
    pub fn hold(&self, account: &str, model: &str, now: u64) -> Option<Hold> {
        let inner = self.fresh();
        let status = inner.accounts.get(account);
        if let Some(limit) = status.and_then(|s| s.limit_for(model, now)) {
            return Some(Hold::Limit(limit.clone()));
        }
        if inner.cooling.get(account).is_some_and(|until| *until > now) {
            return Some(Hold::SignIn);
        }
        let binding = status.and_then(|s| s.binding(model, now));
        binding
            .filter(|w| w.used >= SWITCH_AT)
            .map(|w| Hold::Near(w.window.clone()))
    }

    /// What is known of `account`.
    #[must_use]
    pub fn status(&self, account: &str) -> Option<AccountStatus> {
        self.fresh().accounts.get(account).cloned()
    }

    /// Whether every one of `accounts` is limited for every model, so a
    /// plan has nothing to serve with until one resets.
    #[must_use]
    pub fn exhausted(&self, accounts: &[PlanAccount], now: u64) -> bool {
        let inner = self.fresh();
        let unscoped = |limit: &Limit| {
            limit.until > now
                && limit
                    .window
                    .as_deref()
                    .is_none_or(|w| model_scope(w).is_none())
        };
        !accounts.is_empty()
            && accounts.iter().all(|account| {
                inner
                    .accounts
                    .get(&account.id)
                    .is_some_and(|status| status.limits.iter().any(unscoped))
            })
    }

    /// `account` served a call to `model` for conversation `affinity`:
    /// limits on that model are over, and the conversation stays on it.
    pub fn served(&self, account: &str, model: &str, affinity: Option<&str>, now: u64) {
        let mut inner = self.fresh();
        if let Some(key) = affinity {
            if inner.sticky.len() >= MAX_STICKY && !inner.sticky.contains_key(key) {
                inner
                    .sticky
                    .retain(|_, (_, at)| now.saturating_sub(*at) < STICKY_SECS);
                if inner.sticky.len() >= MAX_STICKY {
                    inner.sticky.clear();
                }
            }
            inner
                .sticky
                .insert(key.to_string(), (account.to_string(), now));
        }
        inner.cooling.remove(account);
        let status = inner.accounts.entry(account.to_string()).or_default();
        let before = status.limits.len();
        status
            .limits
            .retain(|limit| limit.until > now && !limit.holds(model, now));
        let cleared = status.limits.len() != before;
        status.seen_at = now;
        self.save(&mut inner, now, cleared);
    }

    /// The usage `readings` a call `account` served reported.
    pub fn observe(&self, account: &str, readings: &[PlanUsage], now: u64) {
        if readings.is_empty() {
            return;
        }
        let mut inner = self.fresh();
        let status = inner.accounts.entry(account.to_string()).or_default();
        for reading in readings {
            let fresh = WindowReading {
                window: reading.window.clone(),
                used: reading.used,
                resets_at: reading.resets_at,
            };
            match status.windows.iter_mut().find(|w| w.window == fresh.window) {
                Some(window) => *window = fresh,
                None => status.windows.push(fresh),
            }
        }
        status.seen_at = now;
        self.save(&mut inner, now, false);
    }

    /// `account` refused a call: `window` ran out until `until`.
    pub fn limited(&self, account: &str, window: Option<&str>, until: u64, now: u64) {
        let mut inner = self.fresh();
        let status = inner.accounts.entry(account.to_string()).or_default();
        status
            .limits
            .retain(|limit| limit.until > now && limit.window.as_deref() != window);
        status.limits.push(Limit {
            window: window.map(str::to_string),
            until,
        });
        if let Some(window) = window {
            if let Some(reading) = status.windows.iter_mut().find(|w| w.window == window) {
                reading.used = reading.used.max(1.0);
            }
        }
        status.seen_at = now;
        self.save(&mut inner, now, true);
    }

    /// `account`'s sign-in failed: pass it over until `until`.
    pub fn cool(&self, account: &str, until: u64) {
        self.lock().cooling.insert(account.to_string(), until);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The book, with what another process wrote since it was last read.
    fn fresh(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.lock();
        if let Some(file) = &self.file {
            let now = stamp(file);
            if now.is_some() && now != inner.file_stamp {
                if let Some(read) = read_file(file) {
                    merge(&mut inner.accounts, read.accounts);
                }
                inner.file_stamp = now;
            }
        }
        inner
    }

    /// Write the book to its file: at once when `now_too`, else at most
    /// every [`WRITE_EVERY_SECS`].
    fn save(&self, inner: &mut Inner, now: u64, now_too: bool) {
        let Some(file) = &self.file else {
            return;
        };
        if !now_too && now.saturating_sub(inner.written_at) < WRITE_EVERY_SECS {
            return;
        }
        if let Some(read) = read_file(file) {
            merge(&mut inner.accounts, read.accounts);
        }
        inner
            .accounts
            .retain(|_, status| now.saturating_sub(status.seen_at) < FORGET_AFTER_SECS);
        for status in inner.accounts.values_mut() {
            status.limits.retain(|limit| limit.until > now);
        }
        let book = BookFile {
            version: FILE_VERSION,
            accounts: inner.accounts.clone(),
        };
        match write_file(file, &book) {
            Ok(()) => {
                inner.file_stamp = stamp(file);
                inner.written_at = now;
            }
            Err(e) => warn!(file = %file.display(), error = %e, "Could not keep the plan status"),
        }
    }
}

fn sticky_of(inner: &Inner, affinity: &str, now: u64) -> Option<String> {
    inner
        .sticky
        .get(affinity)
        .filter(|(_, at)| now.saturating_sub(*at) < STICKY_SECS)
        .map(|(account, _)| account.clone())
}

/// Take each account from `theirs` that was heard of later than in `ours`.
fn merge(ours: &mut BTreeMap<String, AccountStatus>, theirs: BTreeMap<String, AccountStatus>) {
    for (account, status) in theirs {
        match ours.get(&account) {
            Some(mine) if mine.seen_at >= status.seen_at => {}
            _ => {
                ours.insert(account, status);
            }
        }
    }
}

fn stamp(file: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(file).ok()?;
    #[cfg(unix)]
    let inode = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let inode = 0;
    Some(Stamp {
        modified: meta.modified().ok(),
        len: meta.len(),
        inode,
    })
}

fn read_file(file: &Path) -> Option<BookFile> {
    let raw = std::fs::read(file).ok()?;
    match serde_json::from_slice::<BookFile>(&raw) {
        Ok(book) => Some(book),
        Err(e) => {
            warn!(file = %file.display(), error = %e, "Unreadable plan status; starting afresh");
            None
        }
    }
}

/// Write `book` to `file` whole: to a file beside it, then renamed over it.
fn write_file(file: &Path, book: &BookFile) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(book).map_err(std::io::Error::other)?;
    let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, file)
}
