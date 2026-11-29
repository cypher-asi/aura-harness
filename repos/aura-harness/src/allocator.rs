//! mimalloc's options for the `aura` binary.
//!
//! mimalloc keeps memory it freed committed for `purge_delay` ms (1 s in
//! v3) before it hands it back to the OS. The app frees fast (about
//! 800 MiB a 10 s span with 200 agents for some 25 MiB live), so most of
//! its resident memory was freed memory waiting out that delay. With the
//! delay at 0 and arenas committed on demand, 200 agents hold about half
//! as much (see `docs/performance.md`, `## Memory`).
//!
//! mimalloc reads its options from the environment once, as the process
//! starts, before `main`, and v3's defaults can't be changed at build
//! time. Setting them from inside would take `unsafe` (FFI to
//! `mi_option_set`, or `set_var`). So when they are not set, the binary
//! runs itself again in place, the same process with the same arguments,
//! with them added to its environment ([`tune`]); the second start finds
//! them set and goes on. A user's own setting of either is kept.

use std::ffi::OsString;

/// The options set, as mimalloc's environment variables.
const OPTIONS: [(&str, &str); 2] = [
    ("MIMALLOC_PURGE_DELAY", "0"),
    ("MIMALLOC_ARENA_EAGER_COMMIT", "0"),
];

/// The options `env` has no value for, to set.
fn missing(env: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, &'static str)> {
    OPTIONS
        .into_iter()
        .filter(|(name, _)| env(name).is_none())
        .collect()
}

/// Start the binary again with mimalloc's options set, when they are
/// not. Returns only when they were set already, or the restart could not
/// happen (the binary then runs on mimalloc's defaults, as before). Call
/// it first thing in `main`, before anything else starts.
#[cfg(unix)]
pub(crate) fn tune() {
    use std::os::unix::process::CommandExt;

    let missing = missing(|name| std::env::var_os(name));
    if missing.is_empty() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut args = std::env::args_os();
    let mut command = std::process::Command::new(exe);
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    command.args(args).envs(missing);
    // `exec` replaces this process and returns only when it failed (the
    // binary was replaced or removed meanwhile, say); then carry on.
    let _failed = command.exec();
}

/// Elsewhere the options stay mimalloc's defaults.
#[cfg(not(unix))]
pub(crate) const fn tune() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_options_not_set_are_added() {
        assert_eq!(missing(|_| None), OPTIONS.to_vec());
        let users = |name: &str| (name == "MIMALLOC_PURGE_DELAY").then(|| "250".into());
        assert_eq!(missing(users), [("MIMALLOC_ARENA_EAGER_COMMIT", "0")]);
        assert!(
            missing(|_| Some("1".into())).is_empty(),
            "a restart sets them all"
        );
    }
}
