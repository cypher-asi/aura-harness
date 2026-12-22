//! Which of an owner's plan accounts a managed machine is given.
//!
//! A managed machine gets one account's grant, at its launch and again
//! at each model selection. Turns on this computer move between an
//! owner's accounts as their usage limits run out; without the same
//! knowledge the hub would hand every machine the first linked account,
//! also while it is out and another has room.

use aura_core_auth::PlanAccount;

/// What is known of the usage limits of plan accounts, wherever their
/// calls ran. The app implements it over the usage book its own model
/// calls keep.
pub trait PlanChoice: Send + Sync {
    /// `accounts` in the order to try them for `model`: those with the
    /// most left first, those held back by a limit last, the soonest
    /// back first among them.
    fn rank(&self, accounts: Vec<PlanAccount>, model: &str) -> Vec<PlanAccount>;

    /// When the usage limit holding `model` off `account` resets, in Unix
    /// seconds; `None` when no limit is known to hold it.
    fn limited_until(&self, account: &str, model: &str) -> Option<u64>;

    /// A machine's model call on `account` met a usage limit that named
    /// no reset: pass the account over until `until` (Unix seconds).
    fn limited(&self, account: &str, until: u64);
}
