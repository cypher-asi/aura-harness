//! A machine boxd is making, or has made, that the fleet doesn't keep yet.
//!
//! # Invariant
//!
//! A provision dropped between asking boxd for a machine and keeping it
//! ([`VmFleet::provision_reported`](super::VmFleet::provision_reported))
//! leaves no machine behind: a cancelled start or one that took too long
//! must not leave a machine billing that nothing tracks. The create runs
//! on a task of its own, so a dropped waiter never cuts boxd's create off
//! halfway, and the guard destroys the machine once it is answered.
//!
//! # Failure modes
//!
//! Without a runtime (the app shutting down) the guard can only log; the
//! orphan sweep at the next hub start covers machines of archived agents.

use std::sync::Arc;
use tracing::Instrument;

use tokio::task::JoinHandle;

use crate::error::{CloudError, CloudResult};
use crate::provider::{MachineInfo, MachineOrigin, NewMachine, VmProvider};

enum Allocation {
    Direct(String),
    Managed(Box<MachineInfo>),
}

impl Allocation {
    fn name(&self) -> &str {
        match self {
            Self::Direct(name) => name,
            Self::Managed(machine) => &machine.name,
        }
    }
}

/// Destroys the machine it was given when dropped while armed.
pub(super) struct Unkept {
    provider: Arc<dyn VmProvider>,
    // A detached bootstrap result can be dropped outside its instrumented future.
    boot: tracing::Span,
    /// The create boxd is answering, while it is pending
    pending: Option<JoinHandle<CloudResult<MachineInfo>>>,
    /// The machine boxd made
    allocation: Option<Allocation>,
}

impl Unkept {
    /// A guard over machines `provider` makes.
    pub(super) fn new(provider: Arc<dyn VmProvider>) -> Self {
        Self {
            provider,
            boot: tracing::Span::current(),
            pending: None,
            allocation: None,
        }
    }

    /// Arm a guard for a slot the managed server just bootstrapped.
    pub(super) fn bootstrapped(provider: Arc<dyn VmProvider>, machine: MachineInfo) -> Self {
        Self {
            provider,
            boot: tracing::Span::current(),
            pending: None,
            allocation: Some(Allocation::Managed(Box::new(machine))),
        }
    }

    /// Ask boxd for `spec`'s machine from `origin`, on a task of its own,
    /// and keep it under this guard once made.
    ///
    /// # Errors
    ///
    /// The create's error, or the create's task failing.
    pub(super) async fn create(
        &mut self,
        spec: &NewMachine,
        origin: &MachineOrigin,
    ) -> CloudResult<MachineInfo> {
        let provider = Arc::clone(&self.provider);
        let (spec, origin) = (spec.clone(), origin.clone());
        let pending = self.pending.insert(tokio::spawn(async move {
            provider.create(&spec, &origin).await
        }));
        let created = pending.await;
        self.pending = None;
        let machine = created
            .map_err(|err| CloudError::io("create a machine", std::io::Error::other(err)))??;
        self.allocation = Some(Allocation::Direct(machine.name.clone()));
        Ok(machine)
    }

    /// The machine is kept, or its failure handled as before: leave it.
    pub(super) fn disarm(&mut self) {
        self.pending = None;
        self.allocation = None;
    }

    /// Whether dropping it now would destroy a machine.
    #[cfg(test)]
    pub(super) fn is_armed(&self) -> bool {
        self.pending.is_some() || self.allocation.is_some()
    }
}

impl Drop for Unkept {
    fn drop(&mut self) {
        let (pending, allocation) = (self.pending.take(), self.allocation.take());
        if pending.is_none() && allocation.is_none() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            tracing::warn!(machine = ?allocation.as_ref().map(Allocation::name), "a machine's start was given up with no runtime to destroy it; the next orphan sweep may");
            return;
        };
        let provider = Arc::clone(&self.provider);
        runtime.spawn(destroy_unkept(provider, pending, allocation).instrument(self.boot.clone()));
    }
}

/// Remove the unkept allocation, or the one `pending` makes once boxd
/// answers.
async fn destroy_unkept(
    provider: Arc<dyn VmProvider>,
    pending: Option<JoinHandle<CloudResult<MachineInfo>>>,
    allocation: Option<Allocation>,
) {
    let allocation = match (allocation, pending) {
        (Some(allocation), _) => allocation,
        (None, Some(pending)) => match pending.await {
            Ok(Ok(machine)) => Allocation::Direct(machine.name),
            _ => return,
        },
        (None, None) => return,
    };
    let name = allocation.name();
    tracing::warn!(machine = %name, "a machine's start was given up before the fleet kept it; destroying it");
    let result = match &allocation {
        Allocation::Direct(name) => provider.destroy(name).await,
        Allocation::Managed(machine) => match provider.managed_bootstrap() {
            Some(managed) => managed.cancel(machine).await,
            None => Err(CloudError::InvalidResponse {
                op: "cancel",
                message: "managed startup unavailable".into(),
            }),
        },
    };
    if let Err(err) = result {
        tracing::warn!(machine = %name, error = %err, "could not destroy a machine whose start was given up");
    } else {
        tracing::info!(machine = %name, "unkept machine removed");
    }
}
