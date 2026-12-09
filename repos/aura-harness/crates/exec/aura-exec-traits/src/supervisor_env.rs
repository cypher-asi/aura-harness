//! The variables the desktop app's supervisor starts the app with, which
//! no command the app runs for a check or an agent inherits.
//!
//! The supervisor tells the app it starts that it watches it
//! (`AURA_SUPERVISED`) and how (`AURA_SUPERVISOR_*`: its pid, its run
//! folder, the restarts so far). A process started under the app that
//! sees them takes itself for the supervised app: a `cargo test` the
//! merge queue or an agent's shell runs shows a supervisor no test set
//! up, and a desktop app started there thinks it is supervised already.
//!
//! ## Invariants
//!
//! - A name is the supervisor's when it is [`SUPERVISED`] or starts with
//!   [`SUPERVISOR_PREFIX`], so one the supervisor adds later is covered
//!   without a change here.

use std::ffi::{OsStr, OsString};

/// The variable set while a supervisor watches the app.
pub const SUPERVISED: &str = "AURA_SUPERVISED";
/// The start of every other variable the supervisor sets.
pub const SUPERVISOR_PREFIX: &str = "AURA_SUPERVISOR_";

/// Whether `name` is a variable the supervisor sets.
#[must_use]
pub fn is_supervisor_var(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name == SUPERVISED || name.starts_with(SUPERVISOR_PREFIX))
}

/// The supervisor's variables this process has: the ones a command it
/// starts must have removed.
#[must_use]
pub fn supervisor_vars() -> Vec<OsString> {
    std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| is_supervisor_var(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_supervisors_names_are_its_flag_and_its_prefix() {
        for name in [
            "AURA_SUPERVISED",
            "AURA_SUPERVISOR_PID",
            "AURA_SUPERVISOR_RUN_DIR",
            "AURA_SUPERVISOR_RESTARTS",
        ] {
            assert!(is_supervisor_var(OsStr::new(name)), "{name}");
        }
        for name in [
            "AURA_SUPERVISE",
            "AURA_SUPERVISEDX",
            "PATH",
            "XAURA_SUPERVISED",
        ] {
            assert!(!is_supervisor_var(OsStr::new(name)), "{name}");
        }
    }
}
