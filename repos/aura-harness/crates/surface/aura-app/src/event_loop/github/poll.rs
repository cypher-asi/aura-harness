//! Waiting for `/github connect` to finish in the browser: aura-api is
//! asked for the link every [`POLL_EVERY`] until it shows one newer than
//! the link there was before, or the connect links expire (at most
//! [`POLL_FOR`]).
//!
//! Time is tokio's, so tests run it on a paused clock.

use super::api::{AskError, GithubUser};
use aura_hub_client::github::Connections;
use std::time::Duration;
use tracing::debug;

/// How often aura-api is asked whether the link was made.
pub(super) const POLL_EVERY: Duration = Duration::from_secs(3);
/// The longest a connect is waited for: the life of its links.
pub(super) const POLL_FOR: Duration = Duration::from_secs(15 * 60);

/// How waiting for the link ended.
#[derive(Debug, PartialEq)]
pub(super) enum Waited {
    /// The account was linked; what it reaches now.
    Linked(Connections),
    /// The links expired first.
    Expired,
    /// Asking can't succeed (signed out meanwhile).
    Stopped(AskError),
}

/// How long to wait for links that stop working at `expires_at_ms`, it
/// being `now_ms`: never past [`POLL_FOR`], and the whole of it when the
/// clocks disagree so much the links look expired already.
pub(super) fn budget(expires_at_ms: i64, now_ms: i64) -> Duration {
    let left = expires_at_ms.saturating_sub(now_ms);
    match u64::try_from(left) {
        Ok(left) if left > 0 => Duration::from_millis(left).min(POLL_FOR),
        _ => POLL_FOR,
    }
}

/// Whether `connections` shows a link newer than `since`, the link's
/// `linked_at_ms` before connecting (`None`: there was none).
pub(super) fn is_new_link(connections: &Connections, since: Option<i64>) -> bool {
    connections
        .account
        .as_ref()
        .is_some_and(|account| since.is_none_or(|since| account.linked_at_ms > since))
}

/// Ask `user` for the link every [`POLL_EVERY`] for up to `budget`,
/// until it is newer than `since`. aura-api failing is asked again.
pub(super) async fn wait_for_link(
    user: &dyn GithubUser,
    since: Option<i64>,
    budget: Duration,
) -> Waited {
    let polls = async {
        let mut every = tokio::time::interval(POLL_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick is now: the user hasn't opened the link yet.
        every.tick().await;
        loop {
            every.tick().await;
            match user.connections().await {
                Ok(connections) if is_new_link(&connections, since) => {
                    return Waited::Linked(connections);
                }
                Ok(_) => {}
                Err(AskError::Api(error)) => {
                    debug!(%error, "Could not read the GitHub link; asking again");
                }
                Err(error) => return Waited::Stopped(error),
            }
        }
    };
    tokio::time::timeout(budget.min(POLL_FOR), polls)
        .await
        .unwrap_or(Waited::Expired)
}
