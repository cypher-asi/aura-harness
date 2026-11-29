//! The app's own work runs below the UI in CPU priority, and the commands
//! its agents run below that.
//!
//! Many agents at once can keep every core busy: their own threads and
//! the builds and tests their tools start. The UI draws on a thread of
//! normal priority. The async runtime's threads, the event loop's among
//! them, lower themselves a little as they start ([`agent_thread_start`]),
//! so the UI goes first and a machine kept busy by builds still leaves
//! the loop and the agents the CPU to keep up with the user. The commands
//! agents run start lower still (`aura_exec_tools::priority`), and so do
//! the compute pool's threads.
//!
//! `AURA_AGENT_NICE` says how far below the UI the commands run, in nice
//! levels (0 to 19; 0 leaves everything as it is), and `AURA_RUNTIME_NICE`
//! how far below it the runtime runs (0 to 19, never below the commands).
//! Only Linux keeps a nice level per thread, so elsewhere this does
//! nothing.

pub use aura_exec_tools::priority::lower_this_thread;

/// Nice levels the commands agents run start below the UI unless
/// `AURA_AGENT_NICE` says otherwise.
pub const DEFAULT_NICE: i32 = 10;
/// Nice levels the runtime runs below the UI unless `AURA_RUNTIME_NICE`
/// says otherwise.
pub const DEFAULT_RUNTIME_NICE: i32 = 3;

/// How many nice levels the commands agents run start below the UI:
/// `AURA_AGENT_NICE`, else [`DEFAULT_NICE`].
#[must_use]
pub fn agent_nice() -> i32 {
    nice_from(
        std::env::var("AURA_AGENT_NICE").ok().as_deref(),
        DEFAULT_NICE,
    )
}

/// How many nice levels the runtime runs below the UI:
/// `AURA_RUNTIME_NICE`, else [`DEFAULT_RUNTIME_NICE`], and never more
/// than [`agent_nice`].
#[must_use]
pub fn runtime_nice() -> i32 {
    let runtime = std::env::var("AURA_RUNTIME_NICE").ok();
    nice_from(runtime.as_deref(), DEFAULT_RUNTIME_NICE).min(agent_nice())
}

fn nice_from(value: Option<&str>, default: i32) -> i32 {
    value
        .and_then(|value| value.trim().parse::<i32>().ok())
        .map_or(default, |nice| nice.clamp(0, 19))
}

/// What a runtime's threads run as they start (tokio's
/// `on_thread_start`), so they run [`runtime_nice`] levels below the UI.
/// Called from a thread at the UI's priority, it also has the commands
/// agents run start [`agent_nice`] levels below it.
pub fn agent_thread_start() -> impl Fn() + Send + Sync + 'static {
    aura_exec_tools::priority::commands_below_this_thread(agent_nice());
    helper_thread_start()
}

/// What a thread the UI starts for work no frame waits for runs as it
/// starts, such as the threads highlighting code later, so it runs
/// [`runtime_nice`] levels below the UI, as the runtime's threads do.
pub fn helper_thread_start() -> impl Fn() + Send + Sync + 'static {
    let by = runtime_nice();
    move || lower_this_thread(by)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nice_level_is_read_and_kept_in_range() {
        assert_eq!(nice_from(None, DEFAULT_NICE), DEFAULT_NICE);
        assert_eq!(nice_from(Some(" 5 "), DEFAULT_NICE), 5);
        assert_eq!(nice_from(Some("0"), DEFAULT_NICE), 0, "off");
        assert_eq!(nice_from(Some("40"), DEFAULT_NICE), 19);
        assert_eq!(nice_from(Some("-3"), DEFAULT_NICE), 0, "never above the UI");
        assert_eq!(nice_from(Some("low"), DEFAULT_NICE), DEFAULT_NICE);
        assert_eq!(nice_from(None, DEFAULT_RUNTIME_NICE), DEFAULT_RUNTIME_NICE);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_lowered_thread_and_what_it_starts_run_below_the_rest() {
        use aura_exec_tools::priority::this_thread_nice;
        let (own, child) = std::thread::spawn(|| {
            lower_this_thread(7);
            let own = this_thread_nice();
            let child = std::thread::spawn(this_thread_nice)
                .join()
                .expect("the child thread ran");
            (own, child)
        })
        .join()
        .expect("the thread ran");
        let base = this_thread_nice().expect("this thread's priority");
        // A test runner already niced can't go past 19.
        assert_eq!(own, Some((base + 7).min(19)));
        assert_eq!(child, Some((base + 7).min(19)));
    }
}
