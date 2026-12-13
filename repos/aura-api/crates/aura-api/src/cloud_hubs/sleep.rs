//! Putting a made hub to sleep ([`CloudHubs::sleep`]): its user brought
//! their last coordinator home, so the hub's machine is hibernated until
//! a coordinator moves to the cloud again, whose make wakes it
//! ([`super::Making::refresh_from`]).
//!
//! # Invariants
//!
//! - Only a made hub that nothing is being done to sleeps: one being made
//!   or refreshed, or whose request still holds the lease, is left as it
//!   is.
//! - Sleeping keeps everything: the machine, its key, its grant and its
//!   `hubs` row. It is never a destroy.

use super::making::{MakeState, Making};
use super::{CloudHubs, MakeError, Owner};

impl CloudHubs {
    /// Hibernate the caller's made hub, and say where it stands; `None`
    /// when no hub was ever asked for.
    ///
    /// # Errors
    /// [`MakeError::Boxd`] when boxd can't hibernate it; [`MakeError::Db`].
    pub async fn sleep(&self, owner: &Owner<'_>) -> Result<Option<Making>, MakeError> {
        let now = self.now();
        let Some(mut making) = self.makings.get(owner.tenant).await? else {
            return Ok(None);
        };
        let idle = making.state == MakeState::Ready && !making.is_leased(now);
        if !idle || making.asleep {
            return Ok(Some(making));
        }
        self.boxd.hibernate(&making.machine).await?;
        tracing::info!(machine = %making.machine, "put a cloud hub to sleep");
        making.asleep = true;
        making.updated_at_ms = self.now();
        self.makings.put(owner.tenant, &making).await?;
        Ok(Some(making))
    }
}
