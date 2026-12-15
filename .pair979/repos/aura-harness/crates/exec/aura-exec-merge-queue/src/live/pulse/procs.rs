//! A check's processes as `/proc` shows them (Linux only): each process of
//! its group with its state, CPU time, start and command line.

/// Clock ticks a second in `/proc`'s times: `USER_HZ`, which the kernel
/// fixes at 100 for user space on every architecture the runner runs on.
pub(super) const TICKS: u64 = 100;

/// A process of a check's group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Proc {
    /// Its name (`cargo`, `rustc`)
    pub comm: String,
    /// Its state letter: `Z` for a zombie
    pub state: char,
    /// CPU ticks it used, those of the children it waited for included
    pub cpu_ticks: u64,
    /// When it started, ticks since boot
    pub start_ticks: u64,
    /// Its command line
    pub args: Vec<String>,
}

/// A check's process group at a moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Group {
    /// Its processes, zombies included
    pub procs: Vec<Proc>,
    /// Ticks since boot when it was read
    pub uptime_ticks: u64,
}

/// The fields of a `/proc/<pid>/stat` line the heartbeat reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stat {
    /// Its name, between the parentheses
    pub comm: String,
    /// Its state letter
    pub state: char,
    /// Its process group
    pub pgrp: u32,
    /// `utime + stime + cutime + cstime`
    pub cpu_ticks: u64,
    /// `starttime`
    pub start_ticks: u64,
}

/// What a `/proc/<pid>/stat` line says. Its name is in parentheses and
/// may hold spaces and parentheses itself, so the fields are counted from
/// the last `)`: the state is the third field of the line.
pub(super) fn parse_stat(stat: &str) -> Option<Stat> {
    let (head, rest) = stat.rsplit_once(')')?;
    let (_, comm) = head.split_once('(')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let field = |n: usize| -> Option<u64> {
        let value = fields.get(n.checked_sub(3)?)?;
        // `cutime` and `cstime` are signed; a negative one counts nothing.
        value
            .parse::<u64>()
            .ok()
            .or_else(|| value.parse::<i64>().ok().map(|_| 0))
    };
    let cpu = [14, 15, 16, 17]
        .into_iter()
        .map(field)
        .sum::<Option<u64>>()?;
    Some(Stat {
        comm: comm.to_string(),
        state: fields.first()?.chars().next()?,
        pgrp: u32::try_from(field(5)?).ok()?,
        cpu_ticks: cpu,
        start_ticks: field(22)?,
    })
}

/// `/proc/uptime`'s first figure (`12345.67`) in [`TICKS`].
pub(super) fn parse_uptime(text: &str) -> Option<u64> {
    let first = text.split_whitespace().next()?;
    let (secs, fraction) = first.split_once('.').unwrap_or((first, "0"));
    let hundredths: String = fraction.chars().chain("00".chars()).take(2).collect();
    Some(secs.parse::<u64>().ok()? * TICKS + hundredths.parse::<u64>().ok()?)
}

/// A NUL-separated `/proc/<pid>/cmdline` as its arguments.
pub(super) fn parse_cmdline(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

/// Every process of group `pgid` now.
///
/// # Errors
/// `/proc` can't be listed, or its uptime read.
#[cfg(target_os = "linux")]
pub(super) fn group(pgid: u32) -> std::io::Result<Group> {
    let uptime = std::fs::read_to_string("/proc/uptime")?;
    let uptime_ticks = parse_uptime(&uptime).ok_or(std::io::ErrorKind::InvalidData)?;
    let mut procs = Vec::new();
    for entry in std::fs::read_dir("/proc")?.flatten() {
        let is_pid = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.parse::<u32>().is_ok());
        if !is_pid {
            continue;
        }
        // A process gone meanwhile is not in the group any more.
        let Ok(text) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some(stat) = parse_stat(&text).filter(|stat| stat.pgrp == pgid) else {
            continue;
        };
        let args = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
        procs.push(Proc {
            comm: stat.comm,
            state: stat.state,
            cpu_ticks: stat.cpu_ticks,
            start_ticks: stat.start_ticks,
            args: parse_cmdline(&args),
        });
    }
    Ok(Group {
        procs,
        uptime_ticks,
    })
}

/// Processes can't be read on this platform.
///
/// # Errors
/// Always.
#[cfg(not(target_os = "linux"))]
pub(super) fn group(_pgid: u32) -> std::io::Result<Group> {
    Err(std::io::ErrorKind::Unsupported.into())
}
