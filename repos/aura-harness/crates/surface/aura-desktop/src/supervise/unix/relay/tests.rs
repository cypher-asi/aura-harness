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
