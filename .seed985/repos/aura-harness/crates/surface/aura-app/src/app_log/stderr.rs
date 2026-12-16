//! The desktop's `tracing` output to stderr, written by a thread of its
//! own: each event goes through a bounded channel, so a terminal that
//! stops reading (a stuck or suspended console) can't stall every thread
//! that logs, the event loop among them.
//!
//! # Invariant
//!
//! Logging to stderr never blocks: when [`BACKLOG`] events wait, the next
//! is dropped and counted ([`dropped`], in the swarm journal's heartbeat
//! and stall records). The log file gets every event either way.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::OnceLock;

/// Events that may wait for the terminal before new ones are dropped.
const BACKLOG: usize = 4096;

static SENDER: OnceLock<Option<SyncSender<Vec<u8>>>> = OnceLock::new();

static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Events dropped since the app started because stderr didn't keep up.
pub(crate) fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// The writer thread's end of the channel, started on first use; `None`
/// when the thread couldn't start (events are then written in place).
fn sender() -> Option<&'static SyncSender<Vec<u8>>> {
    SENDER
        .get_or_init(|| {
            let (tx, rx) = sync_channel::<Vec<u8>>(BACKLOG);
            std::thread::Builder::new()
                .name("aura-stderr".to_string())
                .spawn(move || {
                    let mut stderr = io::stderr();
                    for event in rx {
                        let _ = stderr.write_all(&event);
                    }
                })
                .ok()
                .map(|_| tx)
        })
        .as_ref()
}

/// One event's text, handed to the writer thread when `tracing` is done
/// with it.
pub(super) struct Event(Vec<u8>);

/// A writer for one event, as `tracing`'s `MakeWriter` asks.
pub(super) fn writer() -> Event {
    Event(Vec::new())
}

impl Write for Event {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        if self.0.is_empty() {
            return;
        }
        let event = std::mem::take(&mut self.0);
        match sender() {
            Some(tx) => {
                if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                    DROPPED.fetch_add(1, Ordering::Relaxed);
                }
            }
            None => {
                let _ = io::stderr().write_all(&event);
            }
        }
    }
}
