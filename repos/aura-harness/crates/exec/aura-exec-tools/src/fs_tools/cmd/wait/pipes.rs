//! Reading a child's pipes with capped memory: the start and end of
//! each pipe are kept and the middle dropped as it is read.

use super::super::live::LiveOutput;

/// Bytes of a pipe's output kept from its start, and as many from its
/// end; the middle of a runaway program's output is dropped as it is
/// read, so many agents' builds can't fill memory.
pub(in crate::fs_tools::cmd) const PIPE_KEEP_BYTES: usize = 512 * 1024;

/// Output kept from a pipe: its start, its end, and how much was cut
/// between them.
#[derive(Default)]
pub(super) struct Kept {
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    cut: usize,
}

impl Kept {
    fn push(&mut self, mut bytes: &[u8]) {
        if self.head.len() < PIPE_KEEP_BYTES {
            let room = (PIPE_KEEP_BYTES - self.head.len()).min(bytes.len());
            self.head.extend_from_slice(&bytes[..room]);
            bytes = &bytes[room..];
        }
        self.tail.extend(bytes);
        if self.tail.len() > PIPE_KEEP_BYTES {
            let over = self.tail.len() - PIPE_KEEP_BYTES;
            self.tail.drain(..over);
            self.cut += over;
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut head = self.head;
        if self.cut > 0 {
            let cut = self.cut;
            head.extend_from_slice(
                format!("\n... ({cut} bytes of output dropped) ...\n").as_bytes(),
            );
        }
        head.extend(self.tail);
        head
    }
}

/// Read `pipe` to its end, keeping its first and last [`PIPE_KEEP_BYTES`]
/// and a line saying how much was cut between them. `live` is shown every
/// chunk as it is read.
pub(in crate::fs_tools::cmd) fn read_capped<R: std::io::Read>(
    mut pipe: R,
    live: &LiveOutput,
) -> Vec<u8> {
    let mut kept = Kept::default();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        live.push(&chunk[..n]);
        kept.push(&chunk[..n]);
    }
    kept.finish()
}

/// How long to keep reading after the process is dead, or after a stop,
/// for output still in the pipe. Past this, a pipe a background process
/// still holds is given up.
pub(super) const READER_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

/// Whether `reader` has finished, or there was no pipe.
pub(super) fn reader_finished(reader: Option<&std::thread::JoinHandle<()>>) -> bool {
    reader.is_none_or(std::thread::JoinHandle::is_finished)
}

/// Wait out [`READER_GRACE`] for `reader` to finish. One still blocked,
/// on a pipe a background process kept, is left to drain it: joining
/// would wait for that process. What it keeps is capped.
pub(super) fn finish_reader(reader: Option<std::thread::JoinHandle<()>>) {
    let Some(reader) = reader else {
        return;
    };
    let start = std::time::Instant::now();
    while !reader.is_finished() && start.elapsed() < READER_GRACE {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if reader.is_finished() {
        let _ = reader.join();
    }
}

pub(super) fn take_kept(kept: &std::sync::Mutex<Kept>) -> Vec<u8> {
    std::mem::take(
        &mut *kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
    .finish()
}

/// Read `pipe` to its end into `kept`, showing each chunk on `live`.
pub(super) fn spawn_reader<R>(
    pipe: R,
    live: LiveOutput,
    kept: std::sync::Arc<std::sync::Mutex<Kept>>,
) -> std::thread::JoinHandle<()>
where
    R: std::io::Read + Send + 'static,
{
    std::thread::spawn(move || {
        let mut pipe = pipe;
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = match pipe.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            live.push(&chunk[..n]);
            kept.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(&chunk[..n]);
        }
    })
}
