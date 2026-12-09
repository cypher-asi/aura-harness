//! The session's reader, parser and writer threads (see the parent
//! module). They hold the session weakly: dropping its last handle ends
//! it, which closes the PTY and so ends them.

use super::{Inner, SessionEvents, MAX_BATCH};
use crate::emulator::Emulator;
use crate::error::PtyError;
use parking_lot::MutexGuard;
use portable_pty::Child;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant};

/// Bytes asked for per read of the PTY.
const READ_SIZE: usize = 64 * 1024;
/// Reads held between the reader and the parser before the reader waits.
const READS_QUEUED: usize = 64;
/// Most bytes parsed before the screen is offered to a frame waiting for
/// it: well under a millisecond of the slowest output (short lines,
/// each scrolling the screen).
const SLICE: usize = 4 * 1024;

/// The ends of the PTY and the shell, for the threads to own.
pub(super) struct Ends {
    pub(super) reader: Box<dyn Read + Send>,
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) input_rx: mpsc::Receiver<Vec<u8>>,
    pub(super) child: Box<dyn Child + Send + Sync>,
}

/// Start the threads of `inner`.
pub(super) fn start(
    inner: &Arc<Inner>,
    ends: Ends,
    events: Arc<dyn SessionEvents>,
) -> Result<(), PtyError> {
    let Ends {
        reader,
        writer,
        input_rx,
        child,
    } = ends;
    let (output_tx, output_rx) = mpsc::sync_channel(READS_QUEUED);
    spawn("writer", move || write_loop(writer, &input_rx))?;
    spawn("reader", move || read_loop(reader, &output_tx))?;
    let parser = Parser {
        inner: Arc::downgrade(inner),
        output: output_rx,
        events,
    };
    spawn("parser", move || parser.run(child))
}

fn spawn(what: &'static str, work: impl FnOnce() + Send + 'static) -> Result<(), PtyError> {
    std::thread::Builder::new()
        .name(format!("aura-pty-{what}"))
        .spawn(work)
        .map(|_| ())
        .map_err(|source| PtyError::Thread { what, source })
}

/// Write what the session sends, in order, until it closes its end.
fn write_loop(mut writer: Box<dyn Write + Send>, input: &mpsc::Receiver<Vec<u8>>) {
    while let Ok(bytes) = input.recv() {
        if writer
            .write_all(&bytes)
            .and_then(|()| writer.flush())
            .is_err()
        {
            return;
        }
    }
}

/// Pass each read of the PTY on until it closes (Linux reports EIO once
/// the last program holding it exits) or the parser is gone.
fn read_loop(mut reader: Box<dyn Read + Send>, output: &mpsc::SyncSender<Vec<u8>>) {
    let mut buf = vec![0u8; READ_SIZE];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                if output.send(buf[..n].to_vec()).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// [`Emulator::feed`] `bytes` a [`SLICE`] at a time, letting a thread
/// waiting for the screen have it between slices. Whether the shell
/// moved to another folder.
fn feed_sliced(emulator: &mut MutexGuard<'_, Emulator>, bytes: &[u8]) -> bool {
    let mut moved = false;
    for (index, slice) in bytes.chunks(SLICE).enumerate() {
        if index > 0 {
            MutexGuard::bump(emulator);
        }
        moved |= emulator.feed(slice);
    }
    moved
}

struct Parser {
    inner: Weak<Inner>,
    output: mpsc::Receiver<Vec<u8>>,
    events: Arc<dyn SessionEvents>,
}

impl Parser {
    /// Parse until the PTY closes, then wait for the shell and report
    /// its exit.
    fn run(self, mut child: Box<dyn Child + Send + Sync>) {
        while let Some(first) = self.next_read() {
            let Some(inner) = self.inner.upgrade() else {
                return;
            };
            if let Some(first) = first {
                self.parse_batch(&inner, &first);
            } else {
                // A synchronized update ran past its deadline.
                inner.emulator.lock().end_overdue_sync(Instant::now());
            }
            self.changed(&inner);
        }
        let code = child.wait().ok().map(|status| status.exit_code());
        if let Some(inner) = self.inner.upgrade() {
            *inner.exit.lock() = Some(code);
            self.events.exited(code);
            self.changed(&inner);
        }
    }

    /// The next read; `Some(None)` when a synchronized update's deadline
    /// came first; `None` once the reader is gone.
    fn next_read(&self) -> Option<Option<Vec<u8>>> {
        let deadline = self
            .inner
            .upgrade()
            .and_then(|inner| inner.emulator.lock().sync_deadline());
        let Some(deadline) = deadline else {
            return self.output.recv().ok().map(Some);
        };
        let wait = deadline.saturating_duration_since(Instant::now());
        match self.output.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(bytes) => Some(Some(bytes)),
            Err(mpsc::RecvTimeoutError::Timeout) => Some(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Parse `first` and every read already waiting, up to [`MAX_BATCH`]
    /// bytes, as one change; then write the answers the program asked
    /// for and report a new folder. The screen is handed to a frame
    /// waiting to draw it after every [`SLICE`] bytes, so a flood of
    /// output never holds a frame up for more than a slice's parsing.
    fn parse_batch(&self, inner: &Inner, first: &[u8]) {
        let mut moved = false;
        let (replies, cwd) = {
            let mut emulator = inner.emulator.lock();
            let mut parsed = first.len();
            moved |= feed_sliced(&mut emulator, first);
            while parsed < MAX_BATCH {
                let Ok(more) = self.output.try_recv() else {
                    break;
                };
                parsed += more.len();
                MutexGuard::bump(&mut emulator);
                moved |= feed_sliced(&mut emulator, &more);
            }
            let cwd = moved
                .then(|| emulator.cwd().map(Path::to_path_buf))
                .flatten();
            (emulator.take_replies(), cwd)
        };
        if let Some(dir) = cwd {
            self.events.cwd_changed(&dir);
        }
        if !replies.is_empty() {
            if let Some(input) = inner.input.lock().as_ref() {
                let _ = input.send(replies);
            }
        }
    }

    /// Tell the owner the screen changed, unless it was told already and
    /// hasn't drawn it since.
    fn changed(&self, inner: &Inner) {
        *inner.parsed.lock() += 1;
        inner.parsed_signal.notify_all();
        if !inner.dirty.swap(true, Ordering::AcqRel) {
            // Cloned out first: the waker may lock the session itself.
            let waker = inner.waker.lock().clone();
            match waker {
                Some(wake) => wake(),
                None => self.events.changed(),
            }
        }
    }
}
