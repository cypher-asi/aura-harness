//! The app's log file, `AURA_HOME/logs/aura.log`, and beside it the boot
//! journal ([`journal`]), the swarm journal ([`swarm`]) and the freeze
//! watchdog that writes to it ([`watchdog`]).
//!
//! Terminal mode draws on stdout and reads stderr's terminal, so its
//! `tracing` output can't go to either: it goes to this file instead.
//! The desktop window writes it as well as stderr, so what either did
//! can be read back the same way, by a coordinator's `member_log` too.
//!
//! # Invariant
//!
//! The log never grows past [`MAX_BYTES`]: when a write would take it
//! there, it moves to `aura.log.1` (the older ones shifted up, the oldest
//! past [`KEEP`] dropped) and a new `aura.log` begins. Nothing here
//! panics or fails the app: a log that can't be written is skipped.
//! Secrets never reach it: every line is masked first ([`mask`]).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing::Subscriber;
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::fmt::FormatFields;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{fmt, prelude::*, EnvFilter, Layer};

pub(crate) mod journal;
mod mask;
pub(crate) mod stderr;
pub mod supervision;
pub mod swarm;
pub mod watchdog;

/// Apply the log's credential masking before showing a diagnostic in a boot console.
pub(crate) fn mask_message(text: &str) -> String {
    mask::mask(text).into_owned()
}

/// Largest a log file grows before it rotates.
pub(crate) const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Rotated files kept beside the current one: `aura.log.1` to `.KEEP`.
pub(crate) const KEEP: usize = 3;

/// Where the app's log goes in `home`, the resolved `AURA_HOME`.
#[must_use]
pub(crate) fn log_path(home: &Path) -> PathBuf {
    aura_config::app_log_path(home)
}

/// A file that rotates when it would grow past its limit.
struct Rotating {
    path: PathBuf,
    limit: u64,
    keep: usize,
    file: Option<File>,
    size: u64,
}

impl Rotating {
    /// Open (or create) `path`, its folder too, appending.
    fn open(path: PathBuf, limit: u64, keep: usize) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path,
            limit,
            keep,
            file: Some(file),
            size,
        })
    }

    /// `aura.log.<n>`.
    fn rotated(&self, n: usize) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    }

    /// Move the current file to `.1`, the older ones up, and start anew.
    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let _ = fs::remove_file(self.rotated(self.keep));
        for n in (1..self.keep).rev() {
            let from = self.rotated(n);
            if from.exists() {
                fs::rename(&from, self.rotated(n + 1))?;
            }
        }
        if self.keep > 0 {
            fs::rename(&self.path, self.rotated(1))?;
        } else {
            let _ = fs::remove_file(&self.path);
        }
        self.file = Some(
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?,
        );
        self.size = 0;
        Ok(())
    }
}

impl Write for Rotating {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let len = buf.len() as u64;
        if self.size > 0 && self.size + len > self.limit {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Ok(buf.len());
        };
        let written = file.write(buf)?;
        self.size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), File::flush)
    }
}

/// A shared [`Rotating`] that `tracing` writes each event through.
#[derive(Clone)]
struct LogFile(Arc<Mutex<Rotating>>);

impl Write for LogFile {
    /// One formatted event, its secrets masked; it counts as written whole
    /// even when masking changed its length.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let masked = mask::mask(&text);
        match self.0.lock() {
            Ok(mut file) => file.write_all(masked.as_bytes()).map(|()| buf.len()),
            // A writer that panicked holds nothing: drop the event.
            Err(_) => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.0.lock() {
            Ok(mut file) => file.flush(),
            Err(_) => Ok(()),
        }
    }
}

/// The filter of the terminal app's log: `RUST_LOG` when set, else `info`.
fn filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

/// The log at [`log_path`] in `home`, opened to append.
fn log_file(home: &Path) -> io::Result<LogFile> {
    let file = Rotating::open(log_path(home), MAX_BYTES, KEEP)?;
    Ok(LogFile(Arc::new(Mutex::new(file))))
}

/// Fields as the log file writes them, the way [`DefaultFields`] does,
/// under a type of their own: a layer keeps each span's fields formatted
/// once per formatter type, and the desktop's stderr layer formats them
/// in colour.
#[derive(Default)]
struct FileFields(DefaultFields);

impl<'writer> FormatFields<'writer> for FileFields {
    fn format_fields<R: RecordFields>(
        &self,
        writer: Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        self.0.format_fields(writer, fields)
    }
}

/// The layer writing `tracing` output to `file`, without colour.
fn file_layer<S>(file: LogFile) -> impl Layer<S>
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    fmt::layer()
        .with_ansi(false)
        .with_target(true)
        .fmt_fields(FileFields::default())
        .with_writer(move || file.clone())
}

/// Send the terminal app's `tracing` output to [`log_path`] in `home`,
/// never to stdout or stderr. Returns the log's path, or why it couldn't
/// be opened (the app then runs without one).
///
/// # Errors
///
/// When the folder or the file can't be made, or a subscriber is already
/// installed.
pub(crate) fn init(home: &Path) -> io::Result<PathBuf> {
    let file = log_file(home)?;
    tracing_subscriber::registry()
        .with(filter())
        .with(file_layer(file))
        .try_init()
        .map_err(io::Error::other)?;
    journal::open(home);
    swarm::open(home);
    Ok(log_path(home))
}

/// Send the desktop window's `tracing` output, as far as `filter` lets
/// it through, to stderr (never waiting on it: [`stderr`]) and to the log
/// in `AURA_HOME`. A log that can't be opened is skipped: stderr still
/// gets everything.
pub fn start_desktop(filter: EnvFilter) {
    let home = aura_config::AuraHome::resolve().ok();
    let file = home.as_ref().and_then(|home| log_file(&home.path).ok());
    let started = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(stderr::writer))
        .with(file.map(file_layer))
        .try_init();
    if let Some(home) = &home {
        journal::open(&home.path);
        swarm::open(&home.path);
    }
    if started.is_ok() {
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            "aura desktop app started"
        );
    }
}

/// Send terminal mode's `tracing` output to the log in `AURA_HOME`; the
/// screen and its terminal stay untouched. A log that can't be opened is
/// skipped: the app runs without one.
pub fn start() {
    let Ok(home) = aura_config::AuraHome::resolve() else {
        return;
    };
    if let Ok(path) = init(&home.path) {
        tracing::info!(
            log = %path.display(),
            version = env!("CARGO_PKG_VERSION"),
            "aura terminal app started"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn the_log_lives_in_aura_home_logs() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(log_path(home.path()), home.path().join("logs/aura.log"));
    }

    #[test]
    fn a_full_log_rotates_and_the_oldest_drops() {
        let home = tempfile::tempdir().unwrap();
        let path = log_path(home.path());
        let mut log = Rotating::open(path.clone(), 10, 2).unwrap();
        for line in ["first-1\n", "second2\n", "third-3\n", "fourth4\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        log.flush().unwrap();
        assert_eq!(read(&path), "fourth4\n");
        assert_eq!(read(&log.rotated(1)), "third-3\n");
        assert_eq!(read(&log.rotated(2)), "second2\n");
        assert!(!log.rotated(3).exists(), "only two kept");
        for file in [path.clone(), log.rotated(1), log.rotated(2)] {
            assert!(
                fs::metadata(&file).unwrap().len() <= 10,
                "{}",
                file.display()
            );
        }
    }

    #[test]
    fn an_existing_log_is_appended_and_counts_toward_its_limit() {
        let home = tempfile::tempdir().unwrap();
        let path = log_path(home.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "earlier\n").unwrap();
        let mut log = Rotating::open(path.clone(), 12, 1).unwrap();
        log.write_all(b"later!\n").unwrap();
        assert_eq!(
            read(&path),
            "later!\n",
            "the earlier run's log rotated first"
        );
        assert_eq!(read(&log.rotated(1)), "earlier\n");
    }

    #[test]
    fn tracing_events_reach_the_file_not_stdout_or_stderr() {
        let home = tempfile::tempdir().unwrap();
        let path = log_path(home.path());
        let file = LogFile(Arc::new(Mutex::new(
            Rotating::open(path.clone(), MAX_BYTES, KEEP).unwrap(),
        )));
        let layer = fmt::layer()
            .with_ansi(false)
            .with_writer(move || file.clone());
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(layer);
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(agent = "aa", "cloud turn started");
            tracing::debug!("not at info");
        });
        let said = read(&path);
        assert!(
            said.contains("cloud turn started") && said.contains("agent=\"aa\""),
            "{said}"
        );
        assert!(!said.contains("not at info"));
        assert!(!said.contains('\u{1b}'), "no colour codes in a file");
    }

    #[test]
    fn span_fields_reach_the_file_without_another_layers_colour() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aura.log");
        let file = LogFile(Arc::new(Mutex::new(
            Rotating::open(path.clone(), MAX_BYTES, KEEP).unwrap(),
        )));
        let subscriber = tracing_subscriber::registry()
            .with(fmt::layer().with_ansi(true).with_writer(io::sink))
            .with(file_layer(file));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("boot", kind = "start", agent = "ab12");
            let _in_boot = span.enter();
            tracing::info!(stage = "claim", "boot stage done");
        });
        let said = read(&path);
        assert!(
            said.contains("boot{kind=\"start\" agent=\"ab12\"}"),
            "{said}"
        );
        assert!(
            !said.contains('\u{1b}'),
            "no colour codes in a file: {said}"
        );
    }

    #[test]
    fn a_secret_in_an_event_never_reaches_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aura.log");
        let file = LogFile(Arc::new(Mutex::new(
            Rotating::open(path.clone(), MAX_BYTES, KEEP).unwrap(),
        )));
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(move || file.clone()),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(
                url = "postgres://aura:hunter2secret@db:5432/aura",
                "could not connect with DATABASE_URL=postgres://aura:hunter2secret@db:5432/aura"
            );
            tracing::error!(
                error = "401 for key sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUV",
                "model call failed"
            );
            tracing::info!(
                header = "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
                "sent"
            );
        });
        let written = std::fs::read_to_string(&path).unwrap();
        for secret in ["hunter2secret", "sk-ant-api03", "eyJhbGciOiJIUzI1NiJ9"] {
            assert!(!written.contains(secret), "{secret} in:\n{written}");
        }
        assert!(written.contains("[redacted]"), "{written}");
        assert!(
            written.contains("could not connect"),
            "the rest is kept: {written}"
        );
    }
}
