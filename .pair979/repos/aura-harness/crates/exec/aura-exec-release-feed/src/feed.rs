//! Storing landings, each once, classified by a model or by the
//! fallback, and asking again about fallbacks as they fall due.

use crate::classify::{classify, Classified, LandingClassifier};
use crate::fallback::fallback;
use crate::input::{self, LandingInput};
use crate::landing::Landing;
use aura_core_types::release_feed::{Classification, Reclassify, ReleaseRecord};
use aura_core_types::time::now_ms;
use aura_store_db::release_feed::ReleaseFeedStore;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tracing::{debug, info, warn};

mod known;
mod retry;
pub use retry::{backoff, MAX_ATTEMPTS};

/// Called with each record stored or changed, to tell the UI.
pub type OnChange = Arc<dyn Fn(&ReleaseRecord) + Send + Sync>;

/// The repo a feed follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRepo {
    /// Its working tree, where git runs
    pub top: PathBuf,
    /// Its name in the records (its `origin` key, else its folder)
    pub name: String,
    /// The branch it lands on
    pub target: String,
}

/// The time limits and batch sizes of a feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long a model call may take
    pub model: Duration,
    /// How long one git command may take
    pub git: Duration,
    /// How long a fetch of the target may take
    pub fetch: Duration,
    /// Most due records one [`ReleaseFeed::retry_due`] classifies
    pub retries_per_pass: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            model: Duration::from_secs(45),
            git: Duration::from_secs(20),
            fetch: Duration::from_secs(60),
            retries_per_pass: 10,
        }
    }
}

/// One repo's release feed.
pub struct ReleaseFeed {
    pub(crate) store: ReleaseFeedStore,
    classifier: Arc<dyn LandingClassifier>,
    pub(crate) repo: FeedRepo,
    on_change: OnChange,
    pub(crate) limits: Limits,
    /// Commits being classified now, by the hook or the worker
    in_flight: Mutex<HashSet<String>>,
    /// What the queue's history says of past merge commits ([`Self::learn`])
    known: Mutex<HashMap<String, known::Known>>,
}

/// Releases a commit's place in the in-flight set when dropped.
struct Claim<'a> {
    feed: &'a ReleaseFeed,
    commit: String,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.feed.in_flight().remove(&self.commit);
    }
}

impl ReleaseFeed {
    /// A feed of `repo` kept in `store`, asking `classifier`, telling
    /// `on_change` of each record stored or changed.
    pub fn new(
        store: ReleaseFeedStore,
        classifier: Arc<dyn LandingClassifier>,
        repo: FeedRepo,
        on_change: OnChange,
        limits: Limits,
    ) -> Self {
        Self {
            store,
            classifier,
            repo,
            on_change,
            limits,
            in_flight: Mutex::new(HashSet::new()),
            known: Mutex::new(HashMap::new()),
        }
    }

    /// The repo it follows.
    #[must_use]
    pub const fn repo(&self) -> &FeedRepo {
        &self.repo
    }

    /// Store `landing`, classified by the model, else as a fallback due
    /// for another try. Does nothing when its commit has a record or is
    /// being classified. Never fails: a failure is logged and stores what
    /// it can. Returns the record stored.
    pub async fn record_landing(&self, landing: &Landing) -> Option<ReleaseRecord> {
        let _claim = self.claim(&landing.commit)?;
        if self.stored(&landing.commit).await.is_some() {
            return None;
        }
        let input = self.input_of(landing).await;
        let started = std::time::Instant::now();
        let answer = classify(self.classifier.as_ref(), landing, &input, self.limits.model).await;
        let record = self.record_of(landing, &input, answer.map_err(|e| e.reason()), 0);
        info!(
            commit = %landing.commit,
            kind = %record.kind,
            classified = record.is_classified(),
            elapsed_ms = started.elapsed().as_millis(),
            "Release feed recorded a landing"
        );
        self.write(record, true).await
    }

    /// Store each of `landings` that has no record as a fallback due now,
    /// without asking a model: the backfill, and landings found by the
    /// catch-up scan. A landing that has a record only fills in the PR,
    /// entry, branch or author it lacks ([`Self::learn`]), so running it
    /// again changes nothing. Returns how many were stored new.
    pub async fn insert_fallbacks(&self, landings: &[Landing]) -> usize {
        let mut stored = 0;
        for landing in landings {
            let Some(_claim) = self.claim(&landing.commit) else {
                continue;
            };
            let landing = &self.enriched(landing);
            if let Some(existing) = self.stored(&landing.commit).await {
                if let Some(repaired) = Self::repaired(&existing, landing) {
                    self.write(repaired, false).await;
                }
                continue;
            }
            let input = self.input_of(landing).await;
            let mut record = self.record_of(landing, &input, Err(BACKFILLED.to_string()), 0);
            record.reclassify = Some(Reclassify {
                attempts: 0,
                due_ms: now_ms(),
            });
            if self.write(record, true).await.is_some() {
                stored += 1;
            }
        }
        stored
    }

    /// Mark `commit` in flight, or `None` when it is already.
    fn claim(&self, commit: &str) -> Option<Claim<'_>> {
        let fresh = self.in_flight().insert(commit.to_string());
        fresh.then(|| Claim {
            feed: self,
            commit: commit.to_string(),
        })
    }

    fn in_flight(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What git says of `landing`, fetching the target first when the
    /// commit is missing; nothing when git fails, so the fallback still
    /// has the landing's subject.
    pub(crate) async fn input_of(&self, landing: &Landing) -> LandingInput {
        let top = &self.repo.top;
        if !input::has_commit(top, &landing.commit, self.limits.git).await {
            self.fetch_target().await;
        }
        match input::read(top, &landing.commit, self.limits.git).await {
            Ok(input) => input,
            Err(error) => {
                warn!(commit = %landing.commit, %error, "Could not read a landing from git");
                LandingInput::default()
            }
        }
    }

    /// The record of `landing`: the model's `answer`, else the fallback
    /// with the reason it was made, due again after `attempts` failed
    /// tries plus this one.
    pub(crate) fn record_of(
        &self,
        landing: &Landing,
        input: &LandingInput,
        answer: Result<Classified, String>,
        attempts: u32,
    ) -> ReleaseRecord {
        let (note, classified, reclassify) = match answer {
            Ok(note) => {
                let by = Classification::Llm {
                    model: self.classifier.model(),
                    at_ms: now_ms(),
                };
                (note, by, None)
            }
            Err(reason) => {
                debug!(commit = %landing.commit, %reason, "Release note fallback");
                let by = Classification::Fallback { reason };
                (fallback(landing, input), by, retry::next(attempts + 1))
            }
        };
        ReleaseRecord {
            merge_commit: landing.commit.clone(),
            landed_ms: landing.landed_ms,
            repo: self.repo.name.clone(),
            target: self.repo.target.clone(),
            kind: note.kind,
            title: note.title,
            summary: note.summary,
            area: note.area,
            pr: landing.pr,
            branch: landing.branch.clone(),
            author: landing.author.clone(),
            entry: landing.entry.clone(),
            classified,
            reclassify,
        }
    }

    /// The record of `commit`, if any; `None` too when it can't be read.
    pub(crate) async fn stored(&self, commit: &str) -> Option<ReleaseRecord> {
        let store = self.store.clone();
        let commit = commit.to_string();
        match tokio::task::spawn_blocking(move || store.get(&commit)).await {
            Ok(Ok(record)) => record,
            Ok(Err(error)) => {
                warn!(%error, "Could not read the release feed");
                None
            }
            Err(error) => {
                warn!(%error, "The release feed read stopped");
                None
            }
        }
    }

    /// Store `record`, new only when `new`, and tell of it. Returns it
    /// when it was stored.
    pub(crate) async fn write(&self, record: ReleaseRecord, new: bool) -> Option<ReleaseRecord> {
        let store = self.store.clone();
        let row = record.clone();
        let written = tokio::task::spawn_blocking(move || {
            if new {
                store.insert_new(&row)
            } else {
                store.upsert(&row).map(|()| true)
            }
        })
        .await;
        match written {
            Ok(Ok(true)) => {
                (self.on_change)(&record);
                Some(record)
            }
            Ok(Ok(false)) => None,
            Ok(Err(error)) => {
                warn!(commit = %record.merge_commit, %error, "Could not store a release record");
                None
            }
            Err(error) => {
                warn!(%error, "The release feed write stopped");
                None
            }
        }
    }

    /// Fetch the target into the feed's private ref, so a landing made
    /// elsewhere (the cloud runner) can be read. A failure is only logged.
    pub(crate) async fn fetch_target(&self) {
        let refspec = format!(
            "+refs/heads/{0}:refs/aura-release-feed/{0}",
            self.repo.target
        );
        let args = ["fetch", "--no-tags", "--refmap=", "origin", &refspec];
        if let Err(error) = crate::git::run(&self.repo.top, &args, self.limits.fetch).await {
            debug!(%error, "Could not fetch the target for the release feed");
        }
    }
}

/// The reason a backfilled record has no model's answer yet.
const BACKFILLED: &str = "backfill";
