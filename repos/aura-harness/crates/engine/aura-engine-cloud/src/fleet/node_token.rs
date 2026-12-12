//! A node token the hub renews while clients hold it
//! (`docs/cloud-isolation.md` I6).
//!
//! A machine claim's token opens its node for a day. The fleet claims the
//! machine again before then, and on any other re-claim, and swaps the new
//! token into the same cell: every [`crate::hub::node_client::NodeClient`]
//! made from it, such as the app's link to the merge queue runner, calls
//! with the new token from then on, without being made again.
//!
//! ## Invariants
//!
//! - The cell holds the token of the node's latest claim the hub knows
//!   of. A renewal holds [`NodeToken::renewal`] from before it sends the
//!   claim until it swaps the token in, so a call the node refused while
//!   the claim ran can wait for the swap ([`NodeToken::renewed_from`]).
//! - A failed claim leaves the token as it was.

use std::fmt;
use std::sync::Arc;

use aura_config::BoxdToken;
use parking_lot::RwLock;

/// A node token shared by the fleet and the clients that call the node.
#[derive(Clone)]
pub struct NodeToken(Arc<Cell>);

struct Cell {
    current: RwLock<BoxdToken>,
    renewing: tokio::sync::Mutex<()>,
}

impl fmt::Debug for NodeToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NodeToken({})", self.current())
    }
}

impl NodeToken {
    /// A cell holding `token`.
    #[must_use]
    pub fn new(token: BoxdToken) -> Self {
        Self(Arc::new(Cell {
            current: RwLock::new(token),
            renewing: tokio::sync::Mutex::new(()),
        }))
    }

    /// The token to call the node with now.
    #[must_use]
    pub fn current(&self) -> BoxdToken {
        self.0.current.read().clone()
    }

    /// Whether `other` is this very cell, not only the same token.
    #[must_use]
    pub fn is_same_cell(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Start a renewal: held while the claim runs, then
    /// [`Renewal::complete`]d with the token the node took. Dropping it
    /// leaves the token as it was.
    pub(crate) async fn renewal(&self) -> Renewal<'_> {
        Renewal {
            token: self,
            _held: self.0.renewing.lock().await,
        }
    }

    /// The token now, once any renewal under way has ended, when it isn't
    /// `sent`: a call the node refused with `sent` may go again with it.
    /// `None` when the token is still `sent`, so the refusal stands.
    pub async fn renewed_from(&self, sent: &BoxdToken) -> Option<BoxdToken> {
        let _settled = self.0.renewing.lock().await;
        let now = self.current();
        (now != *sent).then_some(now)
    }
}

/// A renewal of a [`NodeToken`] under way.
pub(crate) struct Renewal<'a> {
    token: &'a NodeToken,
    _held: tokio::sync::MutexGuard<'a, ()>,
}

impl Renewal<'_> {
    /// The node took `token`: every client calls with it from now on.
    pub(crate) fn complete(self, token: BoxdToken) {
        *self.token.0.current.write() = token;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_renewal_reaches_every_holder_and_a_refusal_waits_for_it() {
        let token = NodeToken::new(BoxdToken::new("old"));
        let held = token.clone();
        let sent = held.current();
        assert_eq!(token.renewed_from(&sent).await, None, "nothing renewed");

        let renewal = token.renewal().await;
        let waiting = {
            let held = held.clone();
            let sent = sent.clone();
            tokio::spawn(async move { held.renewed_from(&sent).await })
        };
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished(), "waits for the renewal under way");
        renewal.complete(BoxdToken::new("new"));

        let renewed = waiting.await.expect("joined");
        assert_eq!(renewed, Some(BoxdToken::new("new")));
        assert_eq!(held.current(), BoxdToken::new("new"));
        assert!(held.is_same_cell(&token));
    }

    #[tokio::test]
    async fn a_renewal_dropped_keeps_the_token() {
        let token = NodeToken::new(BoxdToken::new("old"));
        drop(token.renewal().await);
        assert_eq!(token.current(), BoxdToken::new("old"));
    }
}
