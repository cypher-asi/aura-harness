//! The child's output, relayed to the supervisor's own by two threads
//! with a bounded queue between them, so a terminal that stops reading
//! (closed, suspended, scrolled back) never blocks the app's writes,
//! never fails them, and never holds up the supervisor's checks.
//!
//! # Invariant
//!
//! The reader never waits on the writer: when [`BACKLOG`] chunks wait,
//! the next is dropped and counted. The reader keeps draining the pipe
//! until the child closes it, whatever the sink does.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, TrySendError};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Chunks that may wait for the sink before new ones are dropped.
const BACKLOG: usize = 256;
/// The most one read takes.
const CHUNK: usize = 8 * 1024;

/// A relay under way. The supervisor lets it run on its own; its tests
/// read how it went.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Relay {
    /// Chunks dropped because the sink didn't keep up
    pub(crate) dropped: Arc<AtomicU64>,
    /// The reader, which ends when the child closes its end
    pub(crate) reader: Option<JoinHandle<()>>,
}

/// Relay `from` to `to` on threads named `name`. A thread that can't be
/// started leaves the pipe unread; the child's writes then fail or wait
/// as they would on a full pipe, which is why this is all-or-nothing:
/// without a writer, the reader drops everything.
pub(crate) fn relay(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
    name: &str,
) -> Relay {
    let (tx, rx) = sync_channel::<Vec<u8>>(BACKLOG);
    let writer = std::thread::Builder::new()
        .name(format!("{name}-write"))
        .spawn(move || {
            for chunk in rx {
                // A sink that fails (a closed terminal) loses the chunk.
                let _ = to.write_all(&chunk).and_then(|()| to.flush());
            }
        });
    let tx = writer.ok().map(|_| tx);
    let dropped = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&dropped);
    let reader = std::thread::Builder::new()
        .name(format!("{name}-read"))
        .spawn(move || {
            let mut buf = vec![0u8; CHUNK];
            loop {
                let read = match from.read(&mut buf) {
                    Ok(0) => return,
                    Ok(read) => read,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return,
                };
                let chunk = buf.get(..read).map(<[u8]>::to_vec).unwrap_or_default();
                let sent = tx.as_ref().map(|tx| tx.try_send(chunk));
                if !matches!(sent, Some(Ok(()) | Err(TrySendError::Disconnected(_)))) {
                    counted.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
    Relay {
        dropped,
        reader: reader.ok(),
    }
}

#[cfg(test)]
mod tests;
