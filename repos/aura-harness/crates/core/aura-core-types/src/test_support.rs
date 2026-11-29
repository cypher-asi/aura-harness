//! Test helpers shared across crates. Compiled in and hidden from the
//! docs (`.cursor/rules.md` §1.6: never behind a cargo feature).
//!
//! [`write_executable`] writes a stand-in program (a fake `gh` or
//! `boxd`, a hook script) without the "Text file busy" race. Tests run
//! in parallel threads, and any of them may fork to run a program. A
//! child forked while this process holds a file open for writing gets a
//! copy of that handle and keeps it until the child execs; running the
//! file in that window fails with `ETXTBSY`. Closing, syncing or renaming
//! the file doesn't help: the forked child holds a handle to the same
//! file under any name. So the file is never opened in this process: a
//! child `sh` writes it from a pipe, sets its mode and exits, and only
//! that child ever held the write handle.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Write `script` to `path` as a program, mode `0755`, from a child
/// `sh`, so that no fork of this process can hold it open.
///
/// # Errors
/// `sh` can't be run, or the file can't be written.
#[doc(hidden)]
pub fn write_executable(path: &Path, script: &str) -> std::io::Result<()> {
    let mut child = Command::new("sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let written = match child.stdin.take() {
        Some(mut input) => input.write_all(script.as_bytes()),
        None => Err(std::io::Error::other("sh has no input")),
    };
    // Its input is closed here, so `cat` ends.
    let status = child.wait()?;
    written?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "writing {} ended with {status}",
            path.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::write_executable;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// Each round writes a fresh program and runs it at once while other
    /// threads fork and exec as fast as they can. With a plain
    /// `std::fs::write` and chmod, some rounds fail with "Text file busy".
    #[cfg(unix)]
    #[test]
    fn a_program_runs_at_once_while_other_threads_fork() {
        let stop = Arc::new(AtomicBool::new(false));
        let forkers: Vec<_> = (0..4)
            .map(|_| {
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = std::process::Command::new("true").status();
                    }
                })
            })
            .collect();
        let dir = tempfile::tempdir().unwrap();
        for round in 0..200 {
            let program = dir.path().join(format!("p{round}"));
            write_executable(&program, "#!/bin/sh\nexit 0\n").unwrap();
            let ran = std::process::Command::new(&program).status();
            assert!(
                ran.as_ref().is_ok_and(|status| status.success()),
                "round {round}: {ran:?}"
            );
        }
        stop.store(true, Ordering::Relaxed);
        for forker in forkers {
            forker.join().unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_program_is_written_whole_and_runnable_by_its_owner() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("echo-hi");
        write_executable(&program, "#!/bin/sh\necho hi\n").unwrap();
        let mode = std::fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let out = std::process::Command::new(&program).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\n");
        let missing = dir.path().join("no/such/dir/p");
        assert!(write_executable(&missing, "x").is_err());
    }
}
