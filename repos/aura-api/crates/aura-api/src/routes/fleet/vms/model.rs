//! Model grants for one authenticated account allocation. The caller never
//! supplies a Boxd name, host, header list or template. Only a private
//! placeholder goes to the guest; the OAuth refresh grant stays on the hub.
mod selection;
use super::*;
use crate::cloud_hubs::boxd::ManagedPlan;
use crate::routes::hub_gateway::{GATEWAY_AUDIENCE, GATEWAY_TOKEN_SECS};
use std::collections::BTreeMap;

const PLAN: &str = "aura.plan";
const ACCOUNT: &str = "aura.plan_binding";

#[derive(Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::routes) enum Plan {
    Grok {
        access_token: String,
    },
    Claude {
        access_token: String,
    },
    Chatgpt {
        access_token: String,
        account_id: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::routes) enum Route {
    Gateway {},
    Plan {
        plan: Plan,
    },
    Select {
        revision: u64,
        // Only explicit null chooses Gateway billing. Missing is not consent.
        #[serde(deserialize_with = "Option::deserialize")]
        plan: Option<Plan>,
    },
}

impl Plan {
    /// The labels binding this plan to the machine of `generation`, as the
    /// old path's `bind` sets them; `None` for access that is not well
    /// formed.
    pub(in crate::routes) fn launch_labels(
        &self,
        generation: &str,
    ) -> Option<BTreeMap<String, String>> {
        self.access().ok()?;
        let binding = self.binding(generation).ok()?;
        Some(BTreeMap::from([
            (PLAN.to_owned(), self.kind().id().to_owned()),
            (ACCOUNT.to_owned(), binding),
        ]))
    }

    /// Register this plan's secret for `owner`'s machine of `generation`
    /// and attach it to `instance`; its claim template.
    pub(in crate::routes) async fn attach_launched(
        &self,
        hubs: &CloudHubs,
        owner: &str,
        generation: &str,
        instance: &str,
    ) -> Result<Value, crate::cloud_hubs::BoxdError> {
        let name = secret_name(owner, generation, self.kind());
        let access = self
            .access()
            .map_err(|_| crate::cloud_hubs::BoxdError::Failed {
                op: "SetVar",
                why: "invalid plan access".into(),
            })?;
        hubs.boxd
            .set_plan_secret(self.kind(), &name, access)
            .await?;
        hubs.boxd.attach_plan_secret(instance, &name).await?;
        Ok(self.template(&name))
    }

    fn kind(&self) -> ManagedPlan {
        match self {
            Self::Claude { .. } => ManagedPlan::Claude,
            Self::Grok { .. } => ManagedPlan::Grok,
            Self::Chatgpt { .. } => ManagedPlan::Chatgpt,
        }
    }

    fn access(&self) -> Result<&str, Error> {
        let token = match self {
            Self::Grok { access_token }
            | Self::Claude { access_token }
            | Self::Chatgpt { access_token, .. } => access_token,
        };
        if !(1..=16384).contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Fleet);
        }
        Ok(token)
    }

    // A rotation must not change the ChatGPT account associated with the
    // fixed account header in the original claim. Never label a VM with PII.
    fn binding(&self, generation: &str) -> Result<String, Error> {
        let account = match self {
            Self::Chatgpt { account_id, .. } => {
                if !(1..=128).contains(&account_id.len())
                    || !account_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                {
                    return Err(Error::Fleet);
                }
                account_id.as_str()
            }
            Self::Claude { .. } => "claude",
            Self::Grok { .. } => "grok",
        };
        Ok(blake3::hash(format!("{generation}:{account}").as_bytes())
            .to_hex()
            .to_string())
    }

    pub(super) fn bind(&self, slot: &mut NewHubVm) -> Result<(), Error> {
        self.access()?;
        let binding = self.binding(slot.labels.get(GENERATION).ok_or(Error::Fleet)?)?;
        slot.labels.insert(PLAN.into(), self.kind().id().into());
        slot.labels.insert(ACCOUNT.into(), binding);
        Ok(())
    }

    fn template(&self, env: &str) -> Value {
        match self {
            Self::Grok { .. } => json!({
                "provider":"grok", "env":env,
                "headers":[["X-XAI-Token-Auth","xai-grok-cli"],
                           ["x-grok-client-version","1.0.13"],
                           ["x-grok-client-identifier","aura"],
                           ["x-grok-client-mode","cli"],
                           ["x-authenticateresponse","authenticate-response"]]
            }),
            Self::Claude { .. } => json!({
                "provider":"claude", "env":env,
                "headers":[["anthropic-beta","oauth-2025-04-20"]],
                "system_preamble":"You are Claude Code, Anthropic's official CLI for Claude."
            }),
            Self::Chatgpt { account_id, .. } => json!({
                "provider":"chatgpt", "env":env,
                "headers":[["originator","codex_cli_rs"],["User-Agent","codex_cli_rs/0.177.4"],
                           ["ChatGPT-Account-ID",account_id]]
            }),
        }
    }
}

fn secret_name(owner: &str, generation: &str, plan: ManagedPlan) -> String {
    // Do not reuse a grant across allocations, even for the same VM name.
    let hash = blake3::hash(generation.as_bytes()).to_hex();
    format!("AURA_{owner}_VM_{}_{}", &hash[..32], plan.id()).to_ascii_uppercase()
}

pub(super) async fn attach(
    hubs: &CloudHubs,
    slot: &NewHubVm,
    account: &Account,
    id: &str,
    diagnostic: &mut Diagnostic,
) -> Result<Vec<Value>, Error> {
    let Some(plan) = &account.plan else {
        return Ok(vec![]);
    };
    diagnostic.stage = "plan_setup";
    let generation = slot.labels.get(GENERATION).ok_or(Error::Fleet)?;
    let name = secret_name(&account.owner, generation, plan.kind());
    hubs.boxd
        .set_plan_secret(plan.kind(), &name, plan.access()?)
        .await
        .map_err(|_| Error::Fleet)?;
    diagnostic.stage = "plan_attachment";
    hubs.boxd
        .attach_plan_secret(id, &name)
        .await
        .map_err(|_| Error::Fleet)?;
    Ok(vec![plan.template(&name)])
}

/// Remove the `kind` plan secret of `owner`'s machine of `generation`.
pub(in crate::routes) async fn remove_launched(
    hubs: &CloudHubs,
    owner: &str,
    generation: &str,
    kind: ManagedPlan,
) -> Result<(), crate::cloud_hubs::BoxdError> {
    hubs.boxd
        .remove_plan_secret(&secret_name(owner, generation, kind))
        .await
}

pub(in crate::routes) async fn remove(
    hubs: &CloudHubs,
    owner: &str,
    labels: &BTreeMap<String, String>,
) -> Result<(), Error> {
    if let Some(name) = selection::attachment(owner, labels)? {
        hubs.boxd
            .remove_plan_secret(&name)
            .await
            .map_err(|_| Error::Fleet)?;
    }
    Ok(())
}

fn verify_reservation(account: &Account, agent: &str, generation: &str) -> Result<(), Error> {
    // Account::target matched the exact name in this tenant's slots. Legacy
    // names require the same persisted member binding and generation, plus
    // Account::verify's name-derived installation check on both VM reads.
    let (member, install) = account.binding.as_ref().ok_or(Error::Fleet)?;
    Account::validate_member(member, install)?;
    if member != agent
        || !crate::config::is_sha256(generation)
        || account.generation.as_deref() != Some(generation)
    {
        return Err(Error::Fleet);
    }
    Ok(())
}

// A wake acknowledgement can precede Boxd's running state. Only wait for a
// starting machine, and pin the instance across every authenticated read.
// Never resume a stopped machine or follow a replacement from this endpoint.
pub(super) async fn running_target(
    hubs: &CloudHubs,
    account: &Account,
    agent: &str,
    diagnostic: &mut Diagnostic,
) -> Result<(Vm, String), Error> {
    let (mut vm, instance) = current(hubs, account).await?.ok_or(Error::Fleet)?;
    if !vm.has_label("aura.agent", agent) || instance.trim().is_empty() {
        return Err(Error::Fleet);
    }
    diagnostic.stage = "model_readiness";
    if vm.status == VmStatus::Starting {
        tokio::time::timeout(Duration::from_secs(6), async {
            while vm.status == VmStatus::Starting {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let (next, id) = current(hubs, account).await?.ok_or(Error::Fleet)?;
                if id != instance || !next.has_label("aura.agent", agent) {
                    return Err(Error::Fleet);
                }
                vm = next;
            }
            Ok(())
        })
        .await
        .map_err(|_| Error::Fleet)??;
    }
    if vm.status != VmStatus::Running {
        return Err(Error::Fleet);
    }
    Ok((vm, instance))
}

pub(super) async fn authorize(
    state: &AppState,
    caller: &AgentCaller,
    account: &Account,
    agent: &str,
    generation: &str,
    route: Route,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    verify_reservation(account, agent, generation)?;
    let hubs = configured(state)?;
    let (vm, instance) = running_target(hubs, account, agent, diagnostic).await?;
    diagnostic.stage = "model_plan";
    let mut target = selection::Target {
        diagnostic,
        hubs,
        account,
        vm: &vm,
        instance: &instance,
    };
    match route {
        Route::Select { revision, plan } => {
            let mut answer = if plan.is_some() {
                json!({"ok":true})
            } else {
                target.diagnostic.operation = Some("gateway_sign");
                gateway(state, caller, agent)?
            };
            let next = target.select(revision, plan.as_ref()).await?;
            answer["revision"] = json!(next);
            Ok(answer)
        }
        // A pre-switch client cannot undo or bypass a newer selection.
        _ if vm.labels.contains_key(selection::REVISION) => {
            target.diagnostic.operation = Some("legacy_revision");
            Err(Error::Fleet)
        }
        Route::Gateway {} if !vm.labels.contains_key(PLAN) => {
            diagnostic.stage = "model_gateway";
            gateway(state, caller, agent)
        }
        Route::Gateway {} => {
            target.diagnostic.operation = Some("legacy_gateway");
            Err(Error::Fleet)
        }
        Route::Plan { plan } => target.renew(generation, &plan).await,
    }
}

fn gateway(state: &AppState, caller: &AgentCaller, agent: &str) -> Result<Value, Error> {
    let signer = state.hub_auth.signer.as_ref().ok_or(Error::Fleet)?;
    let now = aura_zauth::unix_now();
    let claims = json!({
        "iss":state.hub_auth.origin, "aud":GATEWAY_AUDIENCE, "sub":caller.user.as_str(),
        "agent":agent, "iat":now, "exp":now + GATEWAY_TOKEN_SECS, "jti":aura_db::Uuid::now_v7().to_string()
    });
    let token = signer
        .sign_with_typ("JWT", &claims)
        .map_err(|_| Error::Fleet)?;
    Ok(json!({"token":token,"expires_in":GATEWAY_TOKEN_SECS}))
}
