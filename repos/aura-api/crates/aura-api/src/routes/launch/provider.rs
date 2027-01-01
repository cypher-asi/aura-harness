//! [`BoxdProvider`]: the launch phases' [`Provider`] over aura-api's boxd
//! client, for one tenant. Every boxd error becomes a status name only;
//! boxd's text never reaches the launch.

use super::node;
use crate::cloud_hubs::{BoxdError, CloudHubs, NewHubVm, Vm as BoxdVm, VmStatus as BoxdStatus};
use crate::hub_auth::HubAuth;
use crate::routes::fleet::vms::model::Plan;
use crate::routes::fleet::vms::recovery::launched;
use async_trait::async_trait;
use aura_db::Tenant;
use aura_launch::provider::{
    Enrollment, Fault, NodeAnswer, NodeClaim, NodeStart, Provider, ProviderError, Vm, VmSpec,
    VmStatus, GENERATION,
};
use aura_launch::record::Snapshot;
use aura_launch::wire::messages::{ProviderOp, ProviderStatus};
use aura_launch::wire::{PlanAccess, PlanChoice};
use std::collections::BTreeMap;
use std::sync::Arc;

/// boxd as one tenant's launches use it.
pub(super) struct BoxdProvider {
    pub(super) hubs: Arc<CloudHubs>,
    pub(super) hub_auth: Arc<HubAuth>,
    pub(super) tenant: Tenant,
    /// The caller's `aura.owner`: names plan secrets as the old path does.
    pub(super) owner: String,
}

/// How a boxd call failed, by kind only.
pub(super) fn fault(error: &BoxdError) -> Fault {
    match error {
        BoxdError::PermissionDenied { .. } => Fault::Refused(ProviderStatus::PermissionDenied),
        BoxdError::NotFound { .. } => Fault::Refused(ProviderStatus::NotFound),
        BoxdError::AlreadyExists { .. } => Fault::Refused(ProviderStatus::AlreadyExists),
        BoxdError::Unavailable { .. } => Fault::Unreachable,
        // The adapter retains "Code: detail" or just "Code". Match the
        // complete code only. Never pass a message or a local validation
        // error through as a provider status.
        BoxdError::Failed { why, .. } => {
            let code = why.split_once(": ").map_or(why.as_str(), |(code, _)| code);
            Fault::Refused(match code {
                "FailedPrecondition" => ProviderStatus::FailedPrecondition,
                "Unauthenticated" => ProviderStatus::Unauthenticated,
                "InvalidArgument" => ProviderStatus::InvalidArgument,
                "ResourceExhausted" => ProviderStatus::ResourceExhausted,
                "Internal" => ProviderStatus::Internal,
                _ => ProviderStatus::Other,
            })
        }
    }
}

fn failed(op: ProviderOp) -> impl Fn(BoxdError) -> ProviderError {
    move |error| ProviderError::new(op, fault(&error))
}

// Check before projecting away provider-only fields. Recovery, including
// a read after a lost create reply, needs the same isolation as creation.
fn vm(op: ProviderOp, name: &str, found: BoxdVm, instance: String) -> Result<Vm, ProviderError> {
    if found.name != name
        || !found.isolated
        || found.shared
        || instance.trim().is_empty()
        || instance == name
    {
        return Err(ProviderError::new(
            op,
            Fault::Refused(ProviderStatus::FailedPrecondition),
        ));
    }
    Ok(Vm {
        status: match found.status {
            BoxdStatus::Running => VmStatus::Running,
            BoxdStatus::Starting => VmStatus::Starting,
            BoxdStatus::Stopped => VmStatus::Stopped,
            BoxdStatus::Other(_) => VmStatus::Other,
        },
        name: found.name,
        instance,
        labels: found.labels,
        domain: found.domain,
    })
}

fn capture(snapshot: &Snapshot) -> crate::cloud_hubs::boxd::Capture {
    crate::cloud_hubs::boxd::Capture {
        id: snapshot.id.clone(),
        name: snapshot.name.clone(),
        version: snapshot.version,
    }
}

/// The old path's plan, for the same labels, secret names and templates.
fn plan(access: &PlanAccess) -> Plan {
    match access {
        PlanAccess::Grok { access_token } => Plan::Grok {
            access_token: access_token.clone(),
        },
        PlanAccess::Claude { access_token } => Plan::Claude {
            access_token: access_token.clone(),
        },
        PlanAccess::Chatgpt {
            access_token,
            account_id,
        } => Plan::Chatgpt {
            access_token: access_token.clone(),
            account_id: account_id.clone(),
        },
    }
}

impl BoxdProvider {
    fn bearer(&self, generation: &str) -> Option<crate::config::Secret> {
        let signer = self.hub_auth.signer.as_ref()?;
        launched::launch_bearer(signer, generation)
    }

    /// The machine `enrollment` names, as boxd has it now, if it is the
    /// recorded instance with the launch's generation and member.
    async fn enrolled_slot(&self, enrollment: &Enrollment) -> Result<NewHubVm, ProviderError> {
        let found = self
            .get(&enrollment.machine)
            .await?
            .filter(|vm| {
                vm.instance == enrollment.instance
                    && vm.labels.get(GENERATION) == Some(&enrollment.generation)
                    && vm.labels.get("aura.agent") == Some(&enrollment.member)
            })
            .ok_or_else(|| {
                ProviderError::new(
                    ProviderOp::EnrollRecovery,
                    Fault::Refused(ProviderStatus::FailedPrecondition),
                )
            })?;
        Ok(NewHubVm {
            name: found.name,
            size: "2x8".into(),
            labels: found.labels,
        })
    }
}

#[async_trait]
impl Provider for BoxdProvider {
    async fn get(&self, name: &str) -> Result<Option<Vm>, ProviderError> {
        // A single read supplies both the instance and its current labels.
        match self.hubs.boxd.runner_instance(name).await {
            Ok((found, instance)) => vm(ProviderOp::GetVm, name, found, instance).map(Some),
            Err(BoxdError::NotFound { .. }) => Ok(None),
            Err(error) => Err(failed(ProviderOp::GetVm)(error)),
        }
    }

    async fn snapshot_ready(&self, snapshot: &Snapshot) -> Result<bool, ProviderError> {
        self.hubs
            .boxd
            .ready(&capture(snapshot))
            .await
            .map_err(failed(ProviderOp::GetSnapshot))
    }

    async fn create(&self, spec: &VmSpec) -> Result<Vm, ProviderError> {
        let new = NewHubVm {
            name: spec.name.clone(),
            size: spec.size.to_owned(),
            labels: spec.labels.clone(),
        };
        let (made, instance) = self
            .hubs
            .boxd
            .build_machine(&new, Some(&capture(&spec.snapshot)))
            .await
            .map_err(failed(ProviderOp::CreateVm))?;
        // boxd must have made what was asked: isolated, private, labelled.
        if made.labels != new.labels {
            return Err(ProviderError::new(
                ProviderOp::CreateVm,
                Fault::Refused(ProviderStatus::FailedPrecondition),
            ));
        }
        vm(ProviderOp::CreateVm, &new.name, made, instance)
    }

    async fn node_health(&self, instance: &str) -> Result<bool, ProviderError> {
        node::health(&*self.hubs.boxd, instance).await
    }

    async fn claim_ready(&self, instance: &str) -> Result<bool, ProviderError> {
        node::claim_ready(&*self.hubs.boxd, instance).await
    }

    async fn start_node(&self, instance: &str, sha256: &str) -> Result<NodeStart, ProviderError> {
        node::start(&*self.hubs.boxd, instance, sha256).await
    }

    fn plan_labels(
        &self,
        generation: &str,
        access: &PlanAccess,
    ) -> Option<BTreeMap<String, String>> {
        plan(access).launch_labels(generation)
    }

    fn recovery_labels(&self, generation: &str, member: &str) -> BTreeMap<String, String> {
        let bearer = self.bearer(generation);
        launched::launch_labels(&self.hubs, self.tenant, member, bearer.as_ref())
    }

    async fn attach_plan(
        &self,
        instance: &str,
        generation: &str,
        access: &PlanAccess,
    ) -> Result<serde_json::Value, ProviderError> {
        plan(access)
            .attach_launched(&self.hubs, &self.owner, generation, instance)
            .await
            .map_err(failed(ProviderOp::AttachSecret))
    }

    async fn remove_plan(&self, generation: &str, choice: PlanChoice) -> Result<(), ProviderError> {
        let kind = match choice {
            PlanChoice::Claude => crate::cloud_hubs::boxd::ManagedPlan::Claude,
            PlanChoice::Grok => crate::cloud_hubs::boxd::ManagedPlan::Grok,
            PlanChoice::Chatgpt => crate::cloud_hubs::boxd::ManagedPlan::Chatgpt,
        };
        crate::routes::fleet::vms::model::remove_launched(&self.hubs, &self.owner, generation, kind)
            .await
            .map_err(failed(ProviderOp::DeleteSecret))
    }

    async fn claim(
        &self,
        instance: &str,
        claim: &NodeClaim,
    ) -> Result<Option<NodeAnswer>, ProviderError> {
        node::claim(&*self.hubs.boxd, instance, claim).await
    }

    async fn pin_port(&self, instance: &str) -> Result<(), ProviderError> {
        self.hubs
            .boxd
            .pin_node_port(instance)
            .await
            .map_err(failed(ProviderOp::SetProxyPort))
    }

    async fn disable_challenge(&self, instance: &str) -> Result<(), ProviderError> {
        self.hubs
            .boxd
            .disable_node_challenge(instance)
            .await
            .map_err(failed(ProviderOp::SetBrowserChallenge))
    }

    async fn retain(&self, instance: &str) -> Result<(), ProviderError> {
        self.hubs
            .boxd
            .retain_claimed(instance)
            .await
            .map_err(failed(ProviderOp::RetainVm))
    }

    async fn enroll_recovery(&self, enrollment: &Enrollment) -> Result<(), ProviderError> {
        let Some(bearer) = self.bearer(&enrollment.generation) else {
            // No signing key: no machine was labelled for recovery either.
            return Ok(());
        };
        let slot = self.enrolled_slot(enrollment).await?;
        let token = enrollment.node_token.reveal();
        launched::enroll_launched(
            &self.hubs,
            self.tenant,
            &slot,
            &enrollment.instance,
            &token,
            &bearer,
        )
        .await
        .map_err(|_| {
            ProviderError::new(
                ProviderOp::EnrollRecovery,
                Fault::Refused(ProviderStatus::Other),
            )
        })
    }

    async fn hibernate(&self, instance: &str) -> Result<(), ProviderError> {
        self.hubs
            .boxd
            .hibernate(instance)
            .await
            .map_err(failed(ProviderOp::HibernateVm))
    }

    async fn start(&self, instance: &str) -> Result<(), ProviderError> {
        self.hubs
            .boxd
            .start(instance)
            .await
            .map_err(failed(ProviderOp::StartVm))
    }

    async fn destroy(&self, instance: &str) -> Result<(), ProviderError> {
        // A launch records the initial plan, not a later revision's secret.
        // Capture the active binding by immutable id before the VM disappears.
        let current = self
            .hubs
            .boxd
            .get(instance)
            .await
            .map_err(failed(ProviderOp::GetVm))?;
        self.hubs
            .boxd
            .destroy(instance)
            .await
            .map_err(failed(ProviderOp::DestroyVm))?;
        if let Some(vm) = current.filter(|vm| vm.labels.contains_key("aura.model_revision")) {
            crate::routes::fleet::vms::model::remove(&self.hubs, &self.owner, &vm.labels)
                .await
                .map_err(|_| {
                    ProviderError::new(
                        ProviderOp::DeleteSecret,
                        Fault::Refused(ProviderStatus::FailedPrecondition),
                    )
                })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_survives_without_provider_detail_or_guessing_from_text() {
        for (why, expected) in [
            (
                "FailedPrecondition: private",
                ProviderStatus::FailedPrecondition,
            ),
            ("InvalidArgument", ProviderStatus::InvalidArgument),
            ("Unauthenticated: private", ProviderStatus::Unauthenticated),
            (
                "ResourceExhausted: private",
                ProviderStatus::ResourceExhausted,
            ),
            ("Internal: private", ProviderStatus::Internal),
            ("invalid allocation identity", ProviderStatus::Other),
            ("Unknown: FailedPrecondition", ProviderStatus::Other),
            ("FailedPreconditionExtra: private", ProviderStatus::Other),
        ] {
            let error = BoxdError::Failed {
                op: "CreateVm",
                why: why.into(),
            };
            assert!(matches!(fault(&error), Fault::Refused(actual) if actual == expected));
        }
    }
}
