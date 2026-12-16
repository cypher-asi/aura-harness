//! Highlighting kept from one layout to the next, and done on threads of
//! its own when a frame has no time for it.
//!
//! A code block is highlighted whole the first time it is laid out, and
//! what it was highlighted as kept by its text ([`roles`]), so laying it
//! out again at another width or in another theme, or when its chat shows
//! again, highlights nothing. On a thread that [`highlight_later`] marks,
//! as the hosts' frame loops mark the thread they draw on, a block with
//! more than [`LATER_BYTES`] of text to highlight is drawn plain while a
//! thread of this module highlights it. [`colored`] counts what those
//! threads finished: code drawn plain (see [`noting_plain`]) is drawn
//! again once it moves.

use super::{is_plain, roles_of, LineHighlighter, Roles};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use syntect::parsing::SyntaxReference;

/// Most text of a block a thread that highlights later highlights before
/// drawing it: at about 4 µs a byte, 8 ms.
pub(crate) const LATER_BYTES: usize = 2048;

/// About the most memory the roles kept take; past it the blocks laid
/// out longest ago are forgotten.
const KEPT_BYTES: usize = 32 << 20;

/// Threads highlighting later.
const THREADS: usize = 2;

/// Most highlighting waiting for a thread. Past it the oldest is dropped,
/// and what it was for is highlighted when it is laid out again.
const MOST_WAITING: usize = 32;

thread_local! {
    /// Whether code laid out on this thread is highlighted later when
    /// long
    static LATER: Cell<bool> = const { Cell::new(false) };
    /// Whether code was drawn plain on this thread since the innermost
    /// [`noting_plain`] began
    static PLAIN: Cell<bool> = const { Cell::new(false) };
}

/// Highlighting done later so far.
static COLORED: AtomicU64 = AtomicU64::new(0);
/// Highlighting handed to a thread so far.
static HANDED: AtomicU64 = AtomicU64::new(0);
/// Highlighting dropped unrun so far, for want of a thread.
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// Highlighting waiting for a thread or under way on one.
static UNDER_WAY: AtomicUsize = AtomicUsize::new(0);
/// Highlighting waiting for a thread, the newest taken first, as the
/// likeliest to be on screen.
static WAITING: Mutex<Vec<Job>> = Mutex::new(Vec::new());
/// Wakes a thread when highlighting waits.
static READY: Condvar = Condvar::new();
/// Code highlighted so far.
static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);
/// What each thread highlighting later runs as it starts.
static THREAD_START: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub(crate) type Job = Box<dyn FnOnce() + Send>;

/// Have each thread highlighting later run `start` as it starts, as a
/// tokio runtime's `on_thread_start` does: hosts lower those threads
/// below the UI, since no frame waits for them. Only the first call
/// counts, and only for threads not yet started.
pub fn on_thread_start(start: impl Fn() + Send + Sync + 'static) {
    let _ = THREAD_START.set(Box::new(start));
}

/// Have long code laid out on this thread from now on drawn plain while
/// another thread highlights it (`later`), or highlighted before it is
/// drawn, as on every thread at first. Hosts mark the thread they draw
/// on; tests that don't draw the same whatever the timing.
pub fn highlight_later(later: bool) {
    LATER.set(later);
}

/// Whether long code laid out on this thread is highlighted later, for
/// threads laying out for it to do the same.
#[must_use]
pub fn highlights_later() -> bool {
    LATER.get()
}

/// Run `f`, saying too whether code it laid out was drawn plain while
/// highlighted later, to be laid out again once [`colored`] moves.
pub fn noting_plain<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let outer = PLAIN.replace(false);
    let result = f();
    let plain = PLAIN.get();
    PLAIN.set(outer || plain);
    (result, plain)
}

/// Note that code was drawn plain while highlighted later.
pub fn drew_plain() {
    PLAIN.set(true);
}

/// How many times highlighting done later has finished.
#[must_use]
pub fn colored() -> u64 {
    COLORED.load(Ordering::Acquire)
}

/// How much highlighting has been handed to threads, finished and
/// dropped so far, for a frame recorder to say what happened between two
/// frames.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaterCounts {
    pub handed: u64,
    pub colored: u64,
    pub dropped: u64,
}

impl LaterCounts {
    /// What happened from `before` to these counts.
    #[must_use]
    pub const fn since(self, before: Self) -> Self {
        Self {
            handed: self.handed.saturating_sub(before.handed),
            colored: self.colored.saturating_sub(before.colored),
            dropped: self.dropped.saturating_sub(before.dropped),
        }
    }
}

/// The counts of highlighting done later so far.
#[doc(hidden)]
#[must_use]
pub fn later_counts() -> LaterCounts {
    LaterCounts {
        handed: HANDED.load(Ordering::Acquire),
        colored: COLORED.load(Ordering::Acquire),
        dropped: DROPPED.load(Ordering::Acquire),
    }
}

/// Whether highlighting waits for a thread or is under way on one.
#[must_use]
pub fn coloring() -> bool {
    UNDER_WAY.load(Ordering::Acquire) > 0
}

/// Wait up to 10 seconds for the highlighting under way to finish.
#[doc(hidden)]
pub fn wait_for_colors() {
    let deadline = Instant::now() + Duration::from_secs(10);
    while coloring() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
}

/// Run `job` on a thread highlighting later, or now when none started.
pub(crate) fn run_later(job: Job) {
    static STARTED: OnceLock<usize> = OnceLock::new();
    let started = *STARTED.get_or_init(|| {
        (0..THREADS)
            .filter(|i| {
                let name = format!("aura-highlight-{i}");
                thread::Builder::new().name(name).spawn(work).is_ok()
            })
            .count()
    });
    if started == 0 {
        job();
        COLORED.fetch_add(1, Ordering::AcqRel);
        return;
    }
    UNDER_WAY.fetch_add(1, Ordering::AcqRel);
    HANDED.fetch_add(1, Ordering::AcqRel);
    let dropped = {
        let mut waiting = lock(&WAITING);
        waiting.push(job);
        (waiting.len() > MOST_WAITING).then(|| waiting.remove(0))
    };
    READY.notify_one();
    if let Some(dropped) = dropped {
        drop(dropped);
        UNDER_WAY.fetch_sub(1, Ordering::AcqRel);
        DROPPED.fetch_add(1, Ordering::AcqRel);
    }
}

/// A thread highlighting later.
fn work() {
    if let Some(start) = THREAD_START.get() {
        start();
    }
    loop {
        let job = {
            let mut waiting = lock(&WAITING);
            loop {
                if let Some(job) = waiting.pop() {
                    break job;
                }
                waiting = READY.wait(waiting).unwrap_or_else(PoisonError::into_inner);
            }
        };
        // What a job that panics was for stays plain.
        let _ = std::panic::catch_unwind(AssertUnwindSafe(job));
        UNDER_WAY.fetch_sub(1, Ordering::AcqRel);
        COLORED.fetch_add(1, Ordering::AcqRel);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The roles of `lines`, a block of `syntax` code, line by line: kept
/// from before, else highlighted now, else `None` while highlighted later
/// (noted with [`drew_plain`]), when this thread [`highlights_later`] and
/// they are more than [`LATER_BYTES`]. Plain text has no roles.
pub(crate) fn roles(syntax: &'static SyntaxReference, lines: &[String]) -> Option<Arc<[Roles]>> {
    if is_plain(syntax) {
        return None;
    }
    let key = Key::of(syntax, lines);
    let later = highlights_later() && key.bytes > LATER_BYTES;
    let start = {
        let mut store = lock(&STORE);
        if let Some(roles) = store.used(key) {
            return Some(roles);
        }
        later && store.under_way.insert(key)
    };
    if !later {
        let roles = highlight(syntax, lines);
        lock(&STORE).keep(key, Arc::clone(&roles));
        return Some(roles);
    }
    if start {
        let under_way = UnderWay(key);
        let lines = lines.to_vec();
        run_later(Box::new(move || {
            let roles = highlight(syntax, &lines);
            lock(&STORE).keep(under_way.0, roles);
            drop(under_way);
        }));
    }
    drew_plain();
    None
}

/// Each of `lines` of `syntax` code highlighted, in order.
fn highlight(syntax: &SyntaxReference, lines: &[String]) -> Arc<[Roles]> {
    let mut highlighter = LineHighlighter::new(syntax);
    (lines.iter())
        .map(|line| roles_of(&highlighter.tokens(line)))
        .collect()
}

/// The roles of code highlighted, by its text.
#[derive(Default)]
struct Store {
    kept: HashMap<Key, Kept>,
    /// Code being highlighted later
    under_way: HashSet<Key>,
    /// About the memory `kept` takes
    bytes: usize,
    /// Uses so far, the clock [`Kept::used`] is told by
    uses: u64,
}

struct Kept {
    roles: Arc<[Roles]>,
    used: u64,
}

impl Store {
    /// The roles kept for `key`, now the last used.
    fn used(&mut self, key: Key) -> Option<Arc<[Roles]>> {
        self.uses += 1;
        let kept = self.kept.get_mut(&key)?;
        kept.used = self.uses;
        Some(Arc::clone(&kept.roles))
    }

    /// Keep `roles` for `key` within [`KEPT_BYTES`].
    fn keep(&mut self, key: Key, roles: Arc<[Roles]>) {
        self.keep_within(key, roles, KEPT_BYTES);
    }

    /// Keep `roles` for `key`, forgetting the blocks used longest ago
    /// when they take more than `limit`, down to three quarters of it.
    fn keep_within(&mut self, key: Key, roles: Arc<[Roles]>, limit: usize) {
        self.uses += 1;
        let kept = Kept {
            roles,
            used: self.uses,
        };
        if self.kept.insert(key, kept).is_none() {
            self.bytes += key.memory();
        }
        if self.bytes <= limit {
            return;
        }
        let mut by_use: Vec<(u64, Key)> = (self.kept.iter())
            .map(|(key, kept)| (kept.used, *key))
            .collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in by_use {
            if self.bytes <= limit / 4 * 3 {
                break;
            }
            self.kept.remove(&key);
            self.bytes = self.bytes.saturating_sub(key.memory());
        }
    }
}

/// A block of code by its syntax and text: their hash, with the count
/// and length of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    hash: u64,
    lines: usize,
    bytes: usize,
}

impl Key {
    fn of(syntax: &SyntaxReference, lines: &[String]) -> Self {
        let mut hasher = DefaultHasher::new();
        syntax.name.hash(&mut hasher);
        lines.hash(&mut hasher);
        Self {
            hash: hasher.finish(),
            lines: lines.len(),
            bytes: lines.iter().map(String::len).sum(),
        }
    }

    /// About the memory the roles of the block take: a piece to every
    /// few bytes, and a list to each line.
    const fn memory(self) -> usize {
        self.bytes * 2 + self.lines * 32
    }
}

/// Code highlighted later, no longer under way once this drops: when it
/// is done, or when it is dropped unrun.
struct UnderWay(Key);

impl Drop for UnderWay {
    fn drop(&mut self) {
        lock(&STORE).under_way.remove(&self.0);
    }
}

/// The thread that makes it highlights later until it drops.
#[cfg(test)]
pub(crate) struct LaterHere;

#[cfg(test)]
impl LaterHere {
    pub(crate) fn on() -> Self {
        highlight_later(true);
        Self
    }
}

#[cfg(test)]
impl Drop for LaterHere {
    fn drop(&mut self) {
        highlight_later(false);
    }
}

#[cfg(test)]
mod tests;
