//! Only the selected account's inference grant goes to Aura API. Never put
//! it in a VM request, process config, boot event, or persisted fleet state.
use super::{invalid, CloudError, CloudResult, MachineInfo, ManagedProvider};
use crate::hub::plans::VaultPlans;
use crate::plans::PLAN_MARGIN_SECS;
use aura_config::BoxdToken;
use aura_core_auth::{Owner, ProviderKind};
use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::Arc;

/// The error for a 403 with `code`. `explained` is the API's own message
/// ([`explanation`]); it replaces the fixed text, and makes a code this
/// build does not know show its cause instead of a generic denial.
pub(super) fn refusal(
    action: &'static str,
    code: Option<&str>,
    explained: Option<String>,
) -> CloudError {
    let reason = match (action, code) {
        ("bootstrap" | "wake" | "model", Some("VM_ACCESS_DENIED")) => "This account is not authorized for cloud VMs.",
        ("bootstrap" | "wake" | "model", Some("VM_ACCESS_UNAVAILABLE")) => "The service could not verify account authorization.",
        ("bootstrap", Some("VM_REQUEST_INVALID")) => "The launch details do not match this account or are invalid.",
        ("bootstrap", Some("VM_RELEASE_CHANGED")) => "The selected VM release changed before launch.",
        ("select" | "bootstrap",Some("VM_CAPACITY_EXHAUSTED"))=>"No authorized cloud VM slot is available. Existing assignments are unchanged. Ask an administrator for capacity.",
        ("select" | "bootstrap" | "list", Some("VM_SLOT_OCCUPIED")) => {
            return CloudError::SlotOccupied(explained.map_or(Cow::Borrowed("Contact support."), Cow::Owned));
        }
        ("bootstrap", Some("VM_STATUS_UNAVAILABLE")) => "The service could not check for an existing VM.",
        ("bootstrap", Some("VM_CLAIM_FAILED")) => "Node claim failed. VM removed.",
        ("bootstrap", Some("VM_START_FAILED")) => "The VM failed to start and was removed.",
        ("bootstrap", Some("VM_START_UNCONFIRMED")) => return CloudError::UnconfirmedBootstrap(explained.unwrap_or_else(|| "could not confirm VM creation or cleanup".into())),
        ("bootstrap", Some("VM_PLAN_INVALID")) => "Invalid plan access. Reconnect the selected plan.",
        ("bootstrap", Some("VM_PLAN_SETUP")) => "Could not register plan access with Boxd. VM removed.",
        ("bootstrap", Some("VM_PLAN_ATTACHMENT")) => "Boxd did not confirm the VM's plan attachment. VM removed.",
        ("bootstrap", Some("VM_PLAN_CLAIM")) => "Node claim failed with the selected plan. Check the node build and plan placeholder. VM removed.",
        ("bootstrap", Some("VM_PLAN_UNCONFIRMED")) => {
            return CloudError::UnconfirmedBootstrap(explained.unwrap_or_else(|| "could not confirm cleanup after plan setup failed".into()));
        }
        ("model", Some("VM_MODEL_DENIED")) => "Model access denied. Check the VM is running and the selected plan or Gateway is available.",
        _ => match explained {
            Some(reason) => return CloudError::VmRefused { action, reason: Cow::Owned(reason) },
            None => return CloudError::FleetDenied(action),
        },
    };
    let reason = explained.map_or(Cow::Borrowed(reason), Cow::Owned);
    CloudError::VmRefused { action, reason }
}

/// The longest API message shown, in characters.
const MAX_EXPLANATION: usize = 600;

/// The API's message from a refusal body that carries a launch failure
/// (`error.phase`, `error.next` and `error.message`, from aura-api's B2 on).
/// Other bodies' text is never shown. Control characters other than line
/// breaks are dropped and the text is cut to [`MAX_EXPLANATION`].
pub(super) fn explanation(body: &Value) -> Option<String> {
    let error = body.get("error")?;
    error.get("phase")?.as_str()?;
    error.get("next")?.as_str()?;
    let message: String = error
        .get("message")?
        .as_str()?
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(MAX_EXPLANATION)
        .collect();
    let message = message.trim();
    (!message.is_empty()).then(|| message.to_owned())
}

pub(crate) fn plan_for(model: &str) -> CloudResult<Option<ProviderKind>> {
    let valid = |id: &str| {
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    match model.split_once('/') {
        Some(("chatgpt", id)) if valid(id) => Ok(Some(ProviderKind::Chatgpt)),
        Some(("claude", id)) if valid(id) => Ok(Some(ProviderKind::Claude)),
        None if model != "gate" && valid(model) => Ok(None),
        _ => Err(CloudError::Auth(
            "Choose a ChatGPT, Claude, or Aura Gateway model for this managed VM.".into(),
        )),
    }
}

#[derive(Deserialize)]
struct GatewayGrant {
    token: String,
    expires_in: u64,
}

pub(crate) fn check_plan_binding(machine: &MachineInfo, kind: ProviderKind) -> CloudResult<()> {
    if machine.labels.get("aura.plan").map(String::as_str) != Some(kind.id()) {
        return Err(CloudError::Auth(
            "This VM has a different plan binding. Start a new VM for the selected plan.".into(),
        ));
    }
    Ok(())
}

fn binding(machine: &MachineInfo) -> CloudResult<Value> {
    let label = |key: &str| {
        machine
            .labels
            .get(key)
            .filter(|s| crate::build_cache::is_sha256(s))
            .ok_or_else(|| invalid("model"))
    };
    Ok(json!({
        "action":"model", "name":machine.name,
        "agent":label("aura.agent")?, "generation":label("aura.generation")?
    }))
}

pub(super) fn fingerprint(generation: &str, plan: &Value) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    hash.update(generation.as_bytes());
    for key in ["provider", "account_id", "access_token"] {
        hash.update(&[0]);
        hash.update(plan[key].as_str().unwrap_or_default().as_bytes());
    }
    hash.finalize()
}

impl ManagedProvider {
    pub(crate) async fn plan(&self, name: &str, kind: ProviderKind) -> CloudResult<Value> {
        let owner = self.auth.owner();
        let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
        if !matches!(owner, Owner::Zid { .. })
            || !super::bootstrap::account_slot(&format!("aura-vm-{}", &hash[..32]), name)
        {
            return Err(CloudError::Auth(
                "Managed VM owner changed. Restart placement.".into(),
            ));
        }
        let unavailable = || {
            CloudError::Auth(format!(
                "No usable {} plan for this VM. Sign in with /login {} or select a Gateway model.",
                kind.label(),
                kind.id()
            ))
        };
        let source = VaultPlans::for_owner(Arc::clone(&self.auth), owner.clone());
        let account = source
            .accounts(&owner, kind)
            .into_iter()
            .next()
            .ok_or_else(unavailable)?;
        let credential = source
            .account_credential(&owner, kind, &account.id, PLAN_MARGIN_SECS)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        if self.auth.owner() != owner {
            return Err(unavailable());
        }
        let mut plan = json!({"provider":kind.id(), "access_token":credential.bearer});
        if kind == ProviderKind::Chatgpt {
            let (_, id) = source
                .account_headers(&owner, kind, &account.id)
                .into_iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("chatgpt-account-id"))
                .ok_or_else(unavailable)?;
            plan["account_id"] = Value::String(id);
        }
        Ok(plan)
    }

    pub(crate) async fn gateway(&self, machine: &MachineInfo) -> CloudResult<BoxdToken> {
        let mut body = binding(machine)?;
        body["route"] = json!({"kind":"gateway"});
        let grant: GatewayGrant = self.request("model", &body).await?;
        if !(1..=900).contains(&grant.expires_in)
            || grant.token.split('.').count() != 3
            || !grant.token.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        {
            return Err(invalid("model"));
        }
        Ok(BoxdToken::new(grant.token))
    }

    pub(crate) async fn renew(&self, machine: &MachineInfo, kind: ProviderKind) -> CloudResult<()> {
        check_plan_binding(machine, kind)?;
        let mut body = binding(machine)?;
        let plan = self.plan(&machine.name, kind).await?;
        let fingerprint = fingerprint(&machine.labels["aura.generation"], &plan);
        if *self.published_plan.lock() == Some(fingerprint) {
            return Ok(());
        }
        body["route"] = json!({"kind":"plan","plan":plan});
        let response: Value = self.request("model", &body).await?;
        if response["ok"] != true {
            return Err(invalid("model"));
        }
        *self.published_plan.lock() = Some(fingerprint);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_only_explicit_inference_routes() {
        for (id, kind) in [
            ("claude/claude-sonnet-4-6", Some(ProviderKind::Claude)),
            ("chatgpt/gpt-5.4", Some(ProviderKind::Chatgpt)),
            ("claude-sonnet-4-6", None),
        ] {
            assert_eq!(plan_for(id).unwrap(), kind);
        }
        for id in [
            "",
            "gate",
            "local/small",
            "chatgpt/",
            "other/model",
            "claude/a\n",
        ] {
            assert!(plan_for(id).is_err());
        }
    }
}
