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
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    /// A sink that never returns from a write until the test ends.
    struct Stuck(mpsc::Receiver<()>);

    impl Write for Stuck {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Err(std::io::Error::other("the test ended"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A sink that always fails, as a closed terminal does.
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from_raw_os_error(5))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Whether a child writing 8 MiB to stdout relayed to `sink` exits;
    /// with what the relay dropped.
    fn child_exits_writing_through(sink: impl Write + Send + 'static) -> (bool, u64) {
        let mut child = Command::new("sh")
            .args(["-c", "head -c 8388608 /dev/zero"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let relay = relay(child.stdout.take().unwrap(), sink, "test-relay");
        let (done, exited) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(child.wait().map(|status| status.success()));
        });
        // A safety net only: the child exits as soon as it has written.
        let ok = matches!(exited.recv_timeout(Duration::from_secs(120)), Ok(Ok(true)));
        if let Some(reader) = relay.reader {
            reader.join().unwrap();
        }
        (ok, relay.dropped.load(Ordering::Relaxed))
    }

    #[test]
    fn a_terminal_that_never_reads_never_blocks_the_app() {
        let (release, stuck) = mpsc::channel();
        let (exited, dropped) = child_exits_writing_through(Stuck(stuck));
        assert!(exited);
        assert!(dropped > 0, "what the terminal can't take is dropped");
        drop(release);
    }

    #[test]
    fn a_closed_terminal_never_fails_the_apps_writes() {
        let (exited, _) = child_exits_writing_through(Closed);
        assert!(exited);
    }

    #[test]
    fn what_a_sink_takes_arrives_whole() {
        let (tx, rx) = mpsc::channel();
        struct Collect(mpsc::Sender<Vec<u8>>);
        impl Write for Collect {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                let _ = self.0.send(buf.to_vec());
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let relay = relay(&b"hello, terminal"[..], Collect(tx), "test-relay");
        relay.reader.unwrap().join().unwrap();
        let got: Vec<u8> = rx.iter().flatten().collect();
        assert_eq!(got, b"hello, terminal");
    }
}
