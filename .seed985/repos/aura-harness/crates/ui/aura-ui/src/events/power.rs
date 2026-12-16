//! The power menu's stop: what the UI asks for (`UiEvent::PowerStop`)
//! and how the session reports it going (`UiCommand::PowerProgress`).
//!
//! A stop ends every agent's work at a safe point, then checks that
//! aura still builds when it runs from its own source checkout, so the
//! next start does not begin with a broken build.

/// What the user picked in the power menu, besides force quit, which
/// needs nothing from the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PowerStop {
    /// Stop, check the build, then quit
    Shutdown,
    /// Stop, check the build, then start the app again
    Restart,
}

/// Where a power stop has got to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StopStage {
    /// Work is being stopped; `running` turns have not ended yet
    Stopping {
        /// Turns still ending
        running: usize,
    },
    /// Every turn ended (or the grace ran out); the build is checked
    Checking {
        /// The command checking it, as shown to the user
        command: String,
    },
    /// The stop is over: the session has ended
    Stopped {
        /// Turns that had not ended when the grace ran out
        unfinished: usize,
        /// How the build check went
        check: BuildCheck,
    },
}

/// How the build check after a stop went.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BuildCheck {
    /// The app does not run from an aura source checkout
    Skipped,
    /// It builds
    Passed,
    /// It does not build
    Failed {
        /// The command that failed, as shown to the user
        command: String,
        /// Its error lines, cut to a few dozen
        errors: Vec<String>,
    },
}

impl BuildCheck {
    /// Whether the app may quit or restart without asking: the build
    /// passed, or there was none to check.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        matches!(self, Self::Skipped | Self::Passed)
    }
}

/// A step of a power stop, for the UI to show.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PowerProgress {
    /// What the stop is for
    pub stop: PowerStop,
    /// Where it has got to
    pub stage: StopStage,
}
