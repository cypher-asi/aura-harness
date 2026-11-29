//! The CPU priority the commands agents run start at.
//!
//! The app runs its own threads a little below the UI and the commands
//! its agents run (builds, tests, checks) further below, so a build can't
//! slow the UI or the app's own work. A process starts at the priority of
//! the thread that spawns it, and a thread can lower itself but not raise
//! itself back. So a command is spawned from a thread of its own, lowered
//! for it: [`lowered`].
//!
//! The app sets the level once ([`commands_below_this_thread`]); until it
//! does, commands start where the spawning thread runs. Only Linux keeps
//! a nice level per thread, so elsewhere this does nothing.

use std::sync::atomic::{AtomicI32, Ordering};

/// The lowest priority there is, as a nice level.
const LOWEST: i32 = 19;
/// [`COMMAND_NICE`] before the app sets a level.
const UNSET: i32 = i32::MIN;

/// The nice level commands start at, once set.
static COMMAND_NICE: AtomicI32 = AtomicI32::new(UNSET);

/// From now on, start commands `by` nice levels below the calling thread
/// (at most at the lowest priority). Called once, from a thread at the
/// UI's priority, by an app that runs its agents below its UI.
pub fn commands_below_this_thread(by: i32) {
    if let Some(own) = this_thread_nice() {
        COMMAND_NICE.store((own + by.max(0)).min(LOWEST), Ordering::Relaxed);
    }
}

/// The nice level commands start at, when the app set one.
#[must_use]
pub fn command_nice() -> Option<i32> {
    let nice = COMMAND_NICE.load(Ordering::Relaxed);
    (nice != UNSET).then_some(nice)
}

/// Run `f` on a thread at [`command_nice`], so every process it starts,
/// and what those start, begins there. `f` runs on the calling thread
/// when that is at the level or below it already, or no level is set.
///
/// # Errors
///
/// When the thread to run `f` on can't be started.
pub fn lowered<T: Send>(f: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    let Some(target) = lowering(command_nice(), this_thread_nice()) else {
        return Ok(f());
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("aura-command".to_string())
            .spawn_scoped(scope, || {
                set_this_thread_nice(target);
                f()
            })?;
        match thread.join() {
            Ok(value) => Ok(value),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// Lower the calling thread to [`command_nice`] if it runs above it: for
/// a thread started to run commands on.
pub fn lower_for_commands() {
    if let Some(target) = lowering(command_nice(), this_thread_nice()) {
        set_this_thread_nice(target);
    }
}

/// Lower the calling thread `by` nice levels (at most to the lowest
/// priority), and with it everything it starts from now on. Lowering
/// needs no privileges; raising it back would, so this is for threads
/// that stay low.
pub fn lower_this_thread(by: i32) {
    if by <= 0 {
        return;
    }
    if let Some(own) = this_thread_nice() {
        set_this_thread_nice((own + by).min(LOWEST));
    }
}

/// The level a thread at `own` is to be lowered to for commands at
/// `target`; `None` when it is there or below, or either is unknown.
fn lowering(target: Option<i32>, own: Option<i32>) -> Option<i32> {
    target
        .zip(own)
        .and_then(|(target, own)| (own < target).then_some(target))
}

/// The calling thread's nice level, where threads have their own.
#[must_use]
pub fn this_thread_nice() -> Option<i32> {
    #[cfg(target_os = "linux")]
    {
        rustix::process::getpriority_process(Some(rustix::thread::gettid())).ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn set_this_thread_nice(nice: i32) {
    #[cfg(target_os = "linux")]
    {
        let thread = Some(rustix::thread::gettid());
        if let Err(error) = rustix::process::setpriority_process(thread, nice) {
            tracing::debug!(%error, nice, "could not lower a thread's priority");
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = nice;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_thread_above_the_level_is_lowered() {
        assert_eq!(lowering(Some(10), Some(3)), Some(10));
        assert_eq!(lowering(Some(10), Some(10)), None, "there already");
        assert_eq!(lowering(Some(10), Some(15)), None, "never raised");
        assert_eq!(lowering(None, Some(3)), None, "no level set");
        assert_eq!(lowering(Some(10), None), None, "no level of its own");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_command_starts_at_the_level_and_the_caller_stays_where_it_was() {
        let own = this_thread_nice().expect("this thread's level");
        commands_below_this_thread(4);
        let target = (own + 4).min(LOWEST);
        assert_eq!(command_nice(), Some(target));
        let on_thread = lowered(this_thread_nice).expect("the thread started");
        assert_eq!(on_thread, Some(target));
        let output = lowered(|| std::process::Command::new("nice").output())
            .expect("the thread started")
            .expect("nice ran");
        let started_at: i32 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .expect("nice prints the level it runs at");
        assert_eq!(started_at, target, "the process starts at the level");
        assert_eq!(this_thread_nice(), Some(own), "the caller is not lowered");
    }
}
