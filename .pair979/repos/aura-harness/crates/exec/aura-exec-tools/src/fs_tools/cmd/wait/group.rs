//! Killing a command's whole process group, and the status a killed
//! process reports when it could not be reaped.

/// Kill `child`'s process group and wait briefly for it to exit. Never
/// blocks on a process that will not die.
pub(super) fn end_group(child: &mut std::process::Child) {
    signal_group(child.id());
    let _ = child.kill();
    for _ in 0..50 {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
}

/// `SIGKILL` the process group `pid` leads. The leader may already have
/// exited; members it left behind still get the signal.
pub(super) fn signal_group(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

/// Status for a process that was killed and could not be reaped.
pub(super) fn killed_status() -> std::process::ExitStatus {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::from_raw(9)
    }
    #[cfg(not(unix))]
    {
        std::os::windows::process::ExitStatusExt::from_raw(1)
    }
}
