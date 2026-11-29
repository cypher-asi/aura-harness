//! Writing a stand-in program for a test (a fake `gh`) without the
//! "Text file busy" race.
//!
//! Tests run in parallel threads, and any of them may fork to run git.
//! A child forked while this process holds a file open for writing gets
//! a copy of that handle, and keeps it until the child execs. Running
//! the file during that window fails with `ETXTBSY`, "Text file busy".
//! Closing, syncing or renaming the file doesn't help: the forked child
//! holds a handle to the same file whatever its name.
//!
//! So [`write_executable`] never opens the file in this process. A child
//! `sh` writes it from a pipe, sets its mode and exits; only that child
//! ever held the write handle, and it is gone before the program runs.
//! Nothing a later fork could inherit names the file.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Write `script` to `path` as a program, `0755`, from a child process.
///
/// # Panics
/// When `sh` can't be run or the file can't be written: a test helper.
#[doc(hidden)]
pub fn write_executable(path: &Path, script: &str) {
    let mut child = Command::new("sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("could not run sh to write {}: {e}", path.display()));
    let written = child
        .stdin
        .take()
        .map(|mut input| input.write_all(script.as_bytes()));
    let status = child
        .wait()
        .unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
    assert!(
        status.success() && matches!(written, Some(Ok(()))),
        "could not write {}: {status}",
        path.display()
    );
}

#[cfg(test)]
mod tests {
    use super::write_executable;

    /// Each round writes a fresh program and runs it at once, while other
    /// threads fork and exec as fast as they can. With a plain
    /// `std::fs::write` some rounds fail with "Text file busy".
    #[cfg(unix)]
    #[test]
    fn a_program_runs_at_once_while_other_threads_fork() {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let forkers: Vec<_> = (0..4)
            .map(|_| {
                let stop = std::sync::Arc::clone(&stop);
                std::thread::spawn(move || {
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = std::process::Command::new("true").status();
                    }
                })
            })
            .collect();
        let dir = tempfile::tempdir().unwrap();
        for round in 0..200 {
            let program = dir.path().join(format!("p{round}"));
            write_executable(&program, "#!/bin/sh\nexit 0\n");
            let ran = std::process::Command::new(&program).status();
            assert!(
                ran.as_ref().is_ok_and(|status| status.success()),
                "round {round}: {ran:?}"
            );
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for forker in forkers {
            forker.join().unwrap();
        }
    }
}
