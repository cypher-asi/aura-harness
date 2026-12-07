//! Stop a single agent's commands, including detached descendants that retain
//! the command environment. Never signal a process group or a bare PID.

/// Signal visible commands tagged for `agent_id` and this harness instance.
/// Success means the signals were sent, not that every process has exited.
///
/// # Errors
/// Returns an error when discovery is unsupported or an owned process could
/// not be signalled.
#[cfg(target_os = "linux")]
pub async fn stop_owned(agent_id: aura_core_types::AgentId) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let entries = std::fs::read_dir("/proc").map_err(|e| format!("reading /proc: {e}"))?;
        let harness = std::process::id();
        let pids = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            .filter(|&pid| pid > 1 && pid != harness);
        let agent_tag = format!("{}={}", crate::AGENT_ID_VAR, agent_id.to_hex());
        let harness_tag = format!("{}={harness}", crate::HARNESS_PID_VAR);
        stop_matching(
            pids,
            |pid| {
                std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|raw| {
                    owned_environment(&raw, agent_tag.as_bytes(), harness_tag.as_bytes())
                })
            },
            pin_process,
            |fd| {
                use rustix::process::{pidfd_send_signal, Signal};
                match pidfd_send_signal(fd, Signal::KILL) {
                    Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
                    Err(e) => Err(e.to_string()),
                }
            },
        )
    })
    .await
    .map_err(|e| format!("joining process scan: {e}"))?
}

#[cfg(target_os = "linux")]
fn pin_process(pid: u32) -> Result<Option<rustix::fd::OwnedFd>, String> {
    use rustix::process::{pidfd_open, Pid, PidfdFlags};
    let pid = i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .ok_or("invalid pid")?;
    match pidfd_open(pid, PidfdFlags::empty()) {
        Ok(fd) => Ok(Some(fd)),
        Err(rustix::io::Errno::SRCH) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(any(target_os = "linux", test))]
fn owned_environment(raw: &[u8], agent: &[u8], harness: &[u8]) -> bool {
    let mut entries = raw.split(|b| *b == 0);
    entries.clone().any(|entry| entry == agent) && entries.any(|entry| entry == harness)
}

#[cfg(any(target_os = "linux", test))]
fn stop_matching<H>(
    pids: impl IntoIterator<Item = u32>,
    mut owned: impl FnMut(u32) -> bool,
    mut pin: impl FnMut(u32) -> Result<Option<H>, String>,
    mut stop: impl FnMut(H) -> Result<(), String>,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for pid in pids {
        if !owned(pid) {
            continue;
        }
        // Recheck the tags after pinning: the pid might have been recycled
        // since discovery. After this check the handle, unlike the number,
        // cannot be redirected to a replacement process.
        let result = match pin(pid) {
            Ok(Some(handle)) if owned(pid) => stop(handle),
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            errors.push(format!("stopping pid {pid}: {e}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Tagged OS process discovery requires Linux procfs.
///
/// # Errors
/// Always returns an unsupported-platform error.
#[cfg(not(target_os = "linux"))]
pub async fn stop_owned(_agent_id: aura_core_types::AgentId) -> Result<(), String> {
    Err("stopping tagged processes requires Linux".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_owned_mock_requires_both_exact_tags() {
        let environments: &[&[u8]] = &[
            b"AURA_AGENT_ID=a\0AURA_HARNESS_PID=77\0",
            b"AURA_AGENT_ID=ab\0AURA_HARNESS_PID=77\0",
            b"AURA_AGENT_ID=a\0AURA_HARNESS_PID=88\0",
            b"AURA_AGENT_ID=a\0",
            b"",
            // A reparented child retains the tags; no ancestry is required.
            b"AURA_HARNESS_PID=77\0AURA_AGENT_ID=a\0",
        ];
        let mut stopped = Vec::new();
        stop_matching(
            100..106,
            |pid| {
                owned_environment(
                    environments[(pid - 100) as usize],
                    b"AURA_AGENT_ID=a",
                    b"AURA_HARNESS_PID=77",
                )
            },
            |pid| Ok(Some(pid)),
            |handle| {
                stopped.push(handle);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(stopped, [100, 105]);
    }

    #[test]
    fn stop_owned_mock_rechecks_after_pin_and_continues_after_error() {
        let mut checked_first = false;
        let mut stopped = Vec::new();
        let error = stop_matching(
            100..104,
            |pid| pid != 100 || !std::mem::replace(&mut checked_first, true),
            |pid| Ok((pid != 101).then_some(pid)),
            |handle| {
                stopped.push(handle);
                if handle == 102 {
                    Err("denied".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(error, "stopping pid 102: denied");
        assert_eq!(stopped, [102, 103]);
    }
}
