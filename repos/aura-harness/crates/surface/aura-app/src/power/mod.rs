//! What the power menu's Shut down and Restart need beyond stopping the
//! session's work (`event_loop::power_stop`): whether the app runs from
//! an aura source checkout ([`SourceCheckout`]), the build check run in
//! it ([`BuildCommand`]), and starting the app again ([`Relaunch`]).
//!
//! The check builds the binary that is running, in the profile and
//! target directory it was built in, so the binary a restart starts is
//! the one the check just built. Cargo replaces it only when the build
//! succeeds, so a failed check leaves the running build in place.

mod check;
mod checkout;
mod relaunch;

pub use check::{error_lines, BuildCommand, BUILD_TIMEOUT};
pub use checkout::{Profile, SourceCheckout};
pub use relaunch::Relaunch;

/// The build check for the app as it runs now, `None` when it does not
/// run from an aura source checkout.
#[must_use]
pub fn current_build() -> Option<BuildCommand> {
    SourceCheckout::current().map(|checkout| BuildCommand::for_checkout(&checkout))
}
