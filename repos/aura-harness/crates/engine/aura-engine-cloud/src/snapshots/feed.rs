//! A snapshot build shown to every start waiting on the snapshot's gate,
//! not only to the start that began it.
//!
//! ## Invariants
//!
//! - Every start waiting on a snapshot's gate is shown the build under
//!   way as it happens. One that joins late is first shown what it
//!   missed: the build's facts, its last [`CATCH_UP_LINES`] lines, its
//!   progress and its current waiting line.
//! - An event goes to the catch-up and to every watcher under one lock,
//!   so a start joining never misses one or is shown one twice.
//! - The build's stages are not passed on: each start's stages are its
//!   own.
//! - Dropping a [`Watching`] stops showing its start the build and drops
//!   the feed's copy of its reporter. A start's console ends only once
//!   every copy of its reporter is gone, so the feed must not keep one
//!   for a start that stopped waiting.
//! - What the feed shows a start is not logged again ([`tell`]): the
//!   build logged it as it happened, and it runs in another start's span.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::boot::{BootEvent, BootReporter, BootStage};

/// Most of a build's last lines a start joining it late is shown.
pub(super) const CATCH_UP_LINES: usize = 40;

/// The key of the fact a start waiting on a build another start began
/// is told: its own, so the build's `snapshot` fact doesn't replace it.
pub(super) const SHARED_BUILD: &str = "shared build";

/// [`SHARED_BUILD`] while the start waits.
pub(super) const SHARED: &str = "begun by another start; this start waits for it and reuses it";

/// [`SHARED_BUILD`] once the start holds the gate.
pub(super) const SHARED_OVER: &str = "the build this start waited for is over";

/// A snapshot's gate: held by its build for as long as that runs, and
/// the feed showing the build to the starts waiting on it.
#[derive(Debug, Clone, Default)]
pub(super) struct Gate {
    /// Held by the build, or by a start deciding whether to build.
    pub(super) lock: Arc<tokio::sync::Mutex<()>>,
    /// What the build shows, for the starts waiting on `lock`.
    pub(super) feed: BuildFeed,
}

/// What a build has shown so far, for a start joining it late.
#[derive(Debug, Default)]
struct CatchUp {
    /// Its facts by key, in the order first heard.
    facts: Vec<(String, String)>,
    /// Its last [`CATCH_UP_LINES`] lines: stage, whether on stderr, line.
    lines: VecDeque<(BootStage, bool, String)>,
    /// Its latest progress: stage, done, total.
    progress: Option<(BootStage, u64, u64)>,
    /// Its current waiting line: stage, what, limit.
    waiting: Option<(BootStage, String, Option<Duration>)>,
}

impl CatchUp {
    /// Keep what `event` shows. Returns whether it is passed on at all.
    fn keep(&mut self, event: &BootEvent) -> bool {
        match event {
            BootEvent::Stage { .. } | BootEvent::Plan(_) => return false,
            BootEvent::Fact { key, value } => {
                match self.facts.iter_mut().find(|(known, _)| known == key) {
                    Some((_, was)) => was.clone_from(value),
                    None => self.facts.push((key.clone(), value.clone())),
                }
            }
            BootEvent::Log {
                stage,
                stderr,
                line,
            } => {
                if self.lines.len() == CATCH_UP_LINES {
                    self.lines.pop_front();
                }
                self.lines.push_back((*stage, *stderr, line.clone()));
            }
            BootEvent::Progress { stage, done, total } => {
                self.progress = Some((*stage, *done, *total));
            }
            BootEvent::Waiting { stage, what, limit } => {
                self.waiting = what.clone().map(|what| (*stage, what, *limit));
            }
        }
        true
    }

    /// Show `boot` what was kept.
    fn replay(&self, boot: &BootReporter) {
        for (key, value) in &self.facts {
            tell(boot, key, value);
        }
        for (stage, stderr, line) in &self.lines {
            boot.log(*stage, *stderr, line.clone());
        }
        if let Some((stage, done, total)) = self.progress {
            boot.progress(stage, done, total);
        }
        if let Some((stage, what, limit)) = &self.waiting {
            boot.waiting(*stage, what.clone(), *limit);
        }
    }
}

/// A start shown a gate's builds.
#[derive(Debug)]
struct Watcher {
    id: u64,
    boot: BootReporter,
    /// Whether it was told it waits on a build another start began.
    told: bool,
}

/// The starts watching a gate, and what its build has shown.
#[derive(Debug, Default)]
struct Feed {
    watchers: Vec<Watcher>,
    next_id: u64,
    /// Whether a build is under way.
    building: bool,
    catch_up: CatchUp,
}

impl Feed {
    /// Show the builds to `boot` from now on; its watcher's id.
    fn watch(&mut self, boot: &BootReporter, told: bool) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.watchers.push(Watcher {
            id,
            boot: boot.clone(),
            told,
        });
        id
    }
}

/// A gate's builds, shown to every start watching it. Clones share it.
#[derive(Debug, Clone, Default)]
pub(super) struct BuildFeed {
    feed: Arc<Mutex<Feed>>,
}

impl BuildFeed {
    /// A build begins, by the start reporting on `starter`: the starts
    /// already waiting are told it is shared, and `starter` is shown it
    /// too until the guard is dropped.
    pub(super) fn begin(&self, starter: &BootReporter) -> Watching {
        let mut feed = self.feed.lock();
        feed.building = true;
        feed.catch_up = CatchUp::default();
        for watcher in feed.watchers.iter_mut().filter(|watcher| !watcher.told) {
            tell(&watcher.boot, SHARED_BUILD, SHARED);
            watcher.told = true;
        }
        let id = feed.watch(starter, false);
        self.watching(id)
    }

    /// The start reporting on `boot` waits on the gate: it is shown the
    /// build under way, if any, from what it missed on, and the builds
    /// after it, until the guard is dropped.
    pub(super) fn join(&self, boot: &BootReporter) -> Watching {
        let mut feed = self.feed.lock();
        let building = feed.building;
        if building {
            tell(boot, SHARED_BUILD, SHARED);
            feed.catch_up.replay(boot);
        }
        let id = feed.watch(boot, building);
        self.watching(id)
    }

    /// Show `event` of the build to every start watching, and keep it for
    /// those joining later. Stages are not passed on.
    pub(super) fn send(&self, event: &BootEvent) {
        let mut feed = self.feed.lock();
        if !feed.catch_up.keep(event) {
            return;
        }
        for watcher in &feed.watchers {
            watcher.boot.send(event.clone());
        }
    }

    /// The build ended: a start joining from now is shown nothing of it.
    pub(super) fn end(&self) {
        let mut feed = self.feed.lock();
        feed.building = false;
        feed.catch_up = CatchUp::default();
    }

    /// The guard of watcher `id`.
    fn watching(&self, id: u64) -> Watching {
        Watching {
            feed: Arc::clone(&self.feed),
            id,
        }
    }
}

/// A start watching a [`BuildFeed`]; dropping it stops that.
#[derive(Debug)]
#[must_use = "the start stops watching when this is dropped"]
pub(super) struct Watching {
    feed: Arc<Mutex<Feed>>,
    id: u64,
}

impl Watching {
    /// The start's wait is over: it holds the gate. Tells it the build it
    /// waited for is over, when it was told it waits for one.
    pub(super) fn waited(self) {
        let feed = self.feed.lock();
        if let Some(watcher) = feed
            .watchers
            .iter()
            .find(|watcher| watcher.id == self.id && watcher.told)
        {
            tell(&watcher.boot, SHARED_BUILD, SHARED_OVER);
        }
    }
}

/// Show `boot` fact `key` is `value`, without logging it as
/// [`BootReporter::fact`] does.
fn tell(boot: &BootReporter, key: &str, value: &str) {
    boot.send(BootEvent::Fact {
        key: key.to_string(),
        value: value.to_string(),
    });
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.feed
            .lock()
            .watchers
            .retain(|watcher| watcher.id != self.id);
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
