//! Following a check's log as it grows, turning what the check prints
//! into the run's feed: the check script's own `queue-check:` lines, the
//! crate cargo compiles, nextest's test count and failing tests, and a
//! plain `cargo test`'s binary, tests run and failures ([`libtest`]).
//!
//! Lines are read from where the last read stopped, never the whole log
//! again; a log that shrank was replaced by the next check and is read
//! from its start. A passing status and the test count go out at most
//! once per [`EVERY`], the last of them when the check ends.

mod libtest;

use super::pulse::{CheckWatch, LogCounts};
use super::{Feed, Tone};
use libtest::{libtest_line, Libtest};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// How often the log is read.
const READ_EVERY: Duration = Duration::from_millis(250);
/// The least time between two status or count events.
const EVERY: Duration = Duration::from_secs(1);
/// Characters of a line kept.
const LINE_CHARS: usize = 160;
/// Bytes read at most at a time.
const CHUNK: u64 = 256 * 1024;

/// What a line of a check's log says for the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Said {
    /// A line kept in the feed
    Line(String, Tone),
    /// What happens now
    Status(String),
    /// Tests run of all
    Tests(u32, u32),
}

/// Reads lines of a check's log; keeps the test count and what waits to
/// go out.
#[derive(Debug, Default)]
pub(crate) struct Parser {
    done: u32,
    total: u32,
    in_summary: bool,
    status: Option<String>,
    count_changed: bool,
    last_out: Option<Instant>,
    /// The binary libtest runs the tests of now
    binary: Option<String>,
    /// Tests libtest ran so far, in every binary
    ran: u32,
    /// What the heartbeat reports of it
    counts: LogCounts,
}

impl Parser {
    /// What `line` says at `now`: kept lines at once, a status and the
    /// count when [`EVERY`] passed since the last.
    pub(crate) fn read(&mut self, line: &str, now: Instant) -> Vec<Said> {
        let mut said: Vec<Said> = self.kept(line.trim_end(), now).into_iter().collect();
        if self.last_out.is_none_or(|last| now - last >= EVERY) {
            said.extend(self.flush());
            if said.iter().any(|s| !matches!(s, Said::Line(..))) {
                self.last_out = Some(now);
            }
        }
        said
    }

    /// The status and count not sent yet.
    pub(crate) fn flush(&mut self) -> Vec<Said> {
        let mut said = Vec::new();
        if let Some(status) = self.status.take() {
            said.push(Said::Status(status));
        }
        if std::mem::take(&mut self.count_changed) {
            said.push(Said::Tests(self.done, self.total));
        }
        said
    }

    /// What the heartbeat reports of the log so far.
    pub(crate) const fn counts(&self) -> &LogCounts {
        &self.counts
    }

    /// A line to keep, noting the status and count on the way.
    fn kept(&mut self, line: &str, now: Instant) -> Option<Said> {
        let trimmed = line.trim_start();
        if let Some(rest) = line.strip_prefix("queue-check: ") {
            return Some(script_line(rest));
        }
        if let Some(rest) = trimmed.strip_prefix("Compiling ") {
            let name = rest.split_whitespace().next().unwrap_or(rest);
            self.status = Some(format!("compiling {name}"));
            self.counts.compiled = self.counts.compiled.saturating_add(1);
            return None;
        }
        if trimmed.starts_with("error[") || trimmed.starts_with("error: ") {
            return Some(Said::Line(cut(trimmed), Tone::Bad));
        }
        self.test_line(trimmed, now)
    }

    /// nextest's and cargo test's lines.
    fn test_line(&mut self, trimmed: &str, now: Instant) -> Option<Said> {
        if let Some(line) = libtest_line(trimmed) {
            return self.libtest(line, trimmed, now);
        }
        if let Some(total) = nextest_start(trimmed) {
            (self.done, self.total, self.in_summary) = (0, total, false);
            self.count_changed = true;
            return Some(Said::Line(format!("running {total} tests"), Tone::Plain));
        }
        if trimmed.starts_with("Summary [") {
            self.in_summary = true;
            let tone = if trimmed.contains("failed") {
                Tone::Bad
            } else {
                Tone::Good
            };
            return Some(Said::Line(cut(trimmed), tone));
        }
        if self.in_summary {
            return None;
        }
        let (verdict, name) = nextest_result(trimmed)?;
        self.done = self.done.saturating_add(1);
        self.counts.finished = self.counts.finished.saturating_add(1);
        self.count_changed = true;
        (verdict != "PASS").then(|| Said::Line(cut(&format!("{verdict}: {name}")), Tone::Bad))
    }

    /// libtest's `line`, `trimmed` as it came: the binary and tests run
    /// go into the status; a failure, a slow test and a failed binary's
    /// result are lines.
    fn libtest(&mut self, line: Libtest<'_>, trimmed: &str, now: Instant) -> Option<Said> {
        let said = match line {
            Libtest::Binary(binary) => {
                self.binary = Some(binary);
                None
            }
            Libtest::Ran { name, failed } => {
                self.ran = self.ran.saturating_add(1);
                self.counts.finished = self.counts.finished.saturating_add(1);
                self.counts.slow.retain(|(slow, _)| slow != name);
                failed.then(|| Said::Line(cut(&format!("FAILED: {name}")), Tone::Bad))
            }
            Libtest::Slow(name) => {
                self.counts.slow.push((name.to_string(), now));
                Some(Said::Line(
                    cut(&format!("{name}: running for over 60 s")),
                    Tone::Plain,
                ))
            }
            Libtest::Result { failed } => {
                // A binary's tests ended: none of its slow ones runs on.
                self.counts.slow.clear();
                failed.then(|| Said::Line(cut(trimmed), Tone::Bad))
            }
        };
        self.status = Some(match &self.binary {
            Some(binary) => format!("testing {binary}: {} tests run", self.ran),
            None => format!("{} tests run", self.ran),
        });
        said
    }
}

/// A `queue-check: <scope>: <what>` line, its cargo command said
/// plainly; a `queue-check: note: …` as it is.
fn script_line(rest: &str) -> Said {
    if let Some(note) = rest.strip_prefix("note: ") {
        return Said::Line(cut(note), Tone::Plain);
    }
    let Some((scope, what)) = rest.split_once(": ") else {
        return Said::Line(cut(rest), Tone::Plain);
    };
    let what = what.trim();
    let plain = if what.contains("nextest run") {
        "testing with nextest"
    } else if what.contains("test --doc") {
        "running doctests"
    } else if what.contains("cargo test") {
        "testing"
    } else if what.contains("cargo build") {
        "building"
    } else {
        what
    };
    Said::Line(cut(&format!("{scope}: {plain}")), Tone::Plain)
}

/// The test count of nextest's `Starting 2115 tests across 40 binaries`.
fn nextest_start(trimmed: &str) -> Option<u32> {
    let rest = trimmed.strip_prefix("Starting ")?;
    let (count, after) = rest.split_once(' ')?;
    after.starts_with("test").then(|| count.parse().ok())?
}

/// The verdict and test of nextest's `PASS [   0.012s] crate test::name`.
fn nextest_result(trimmed: &str) -> Option<(&str, &str)> {
    let (verdict, rest) = trimmed.split_once(" [")?;
    if !matches!(verdict, "PASS" | "FAIL" | "TIMEOUT" | "SIGSEGV" | "SIGABRT") {
        return None;
    }
    let (_, name) = rest.split_once("] ")?;
    Some((verdict, name.trim()))
}

/// `text` cut to [`LINE_CHARS`] characters.
fn cut(text: &str) -> String {
    let mut chars = text.chars();
    let mut kept: String = chars.by_ref().take(LINE_CHARS).collect();
    if chars.next().is_some() {
        kept.push('…');
    }
    kept
}

/// A log followed into a feed until [`LogTail::finish`].
pub(crate) struct LogTail {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

impl LogTail {
    /// Follow `log` into `feed`'s run under way, counting what the
    /// heartbeat reports into `watch`.
    pub(crate) fn follow(log: PathBuf, feed: Feed, watch: CheckWatch) -> Self {
        let stop = CancellationToken::new();
        let token = stop.clone();
        let task = tokio::spawn(async move { tail(log, (feed, watch), token).await });
        Self { stop, task }
    }

    /// Read what is left of the log, send the last status and count, and
    /// stop.
    pub(crate) async fn finish(self) {
        self.stop.cancel();
        if let Err(error) = self.task.await {
            tracing::debug!(%error, "A check log's follower ended badly");
        }
    }
}

/// Where a read of the log stands.
#[derive(Default)]
struct Reading {
    offset: u64,
    partial: String,
    parser: Parser,
}

async fn tail(log: PathBuf, (feed, watch): (Feed, CheckWatch), stop: CancellationToken) {
    let mut reading = Reading::default();
    loop {
        let stopping = tokio::select! {
            () = stop.cancelled() => true,
            () = tokio::time::sleep(READ_EVERY) => false,
        };
        while reading.read_more(&log, &feed).await {}
        watch.counted(reading.parser.counts());
        if stopping {
            break;
        }
    }
    if !reading.partial.is_empty() {
        let line = std::mem::take(&mut reading.partial);
        send(&feed, reading.parser.read(&line, Instant::now()));
    }
    send(&feed, reading.parser.flush());
}

impl Reading {
    /// Read the next chunk of `log` into `feed`; whether a whole chunk
    /// was read, so more may wait.
    async fn read_more(&mut self, log: &PathBuf, feed: &Feed) -> bool {
        let Ok(mut file) = tokio::fs::File::open(log).await else {
            return false;
        };
        let len = file.metadata().await.map_or(0, |meta| meta.len());
        if len < self.offset {
            (self.offset, self.partial) = (0, String::new());
        }
        if len == self.offset
            || file
                .seek(std::io::SeekFrom::Start(self.offset))
                .await
                .is_err()
        {
            return false;
        }
        let mut bytes = Vec::new();
        let read = (&mut file)
            .take(CHUNK)
            .read_to_end(&mut bytes)
            .await
            .unwrap_or(0);
        self.offset += read as u64;
        feed.output(&bytes);
        self.partial.push_str(&String::from_utf8_lossy(&bytes));
        // Lossy decoding keeps every ASCII byte, so no `\n` read means no
        // line ended: a long unfinished line is not scanned again.
        if bytes.contains(&b'\n') {
            let now = Instant::now();
            let parser = &mut self.parser;
            take_lines(&mut self.partial, |line| send(feed, parser.read(line, now)));
        }
        read as u64 == CHUNK
    }
}

/// Hands each whole line of `text` to `each`, without its `\n` and any
/// `\r` before it, in one pass; the unfinished end stays in `text`.
fn take_lines(text: &mut String, mut each: impl FnMut(&str)) {
    let mut taken = 0;
    for line in text.split_inclusive('\n') {
        let Some(whole) = line.strip_suffix('\n') else {
            break;
        };
        each(whole.trim_end_matches('\r'));
        taken += line.len();
    }
    // `taken` ends just after a `\n`, so on a character boundary.
    text.drain(..taken);
}

fn send(feed: &Feed, said: Vec<Said>) {
    for said in said {
        match said {
            Said::Line(text, tone) => feed.line(text, tone),
            Said::Status(text) => feed.status(text),
            Said::Tests(done, total) => feed.tests(done, total),
        }
    }
}

#[cfg(test)]
mod perf;
#[cfg(test)]
mod split_tests;
#[cfg(test)]
mod tests;
