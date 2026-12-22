//! Only the selected account's inference grant goes to Aura API. Never put
//! it in a VM request, process config, boot event, or persisted fleet state.
use super::plan_account::PlanAsk;
use super::{invalid, CloudError, CloudResult, MachineInfo, ManagedProvider};
use crate::hub::plans::VaultPlans;
use crate::plans::PLAN_MARGIN_SECS;
use aura_config::BoxdToken;
use aura_core_auth::{Owner, ProviderKind};
use aura_launch::wire::{Code, LaunchFailure, Next, Phase};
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

/// The launch failure a refusal body carries, as the API wrote it for
/// the user: who stopped the request, why and what to do next. The old
/// `code` beside it is replaced by the failure's own (`launch_code`), and
/// the message is cleaned as [`explanation`] cleans it.
pub(super) fn launch_failure(body: &Value) -> Option<LaunchFailure> {
    let message = explanation(body)?;
    let mut error = body.get("error")?.clone();
    if let Some(code) = error.get("launch_code").cloned() {
        error["code"] = code;
    }
    let mut failure: LaunchFailure = serde_json::from_value(error).ok()?;
    failure.message = message;
    Some(failure)
}

/// This app declined to select a model, before asking the Aura API.
fn declined(next: Next, message: impl Into<String>) -> CloudError {
    CloudError::declined(Phase::FirstTurn, Code::ModelAccess, next, message)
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
        _ => Err(declined(
            Next::None,
            format!("`{model}` cannot run on a managed VM. Choose a ChatGPT, Claude or Aura Gateway model with `/model`."),
        )),
    }
}

#[derive(Deserialize)]
struct GatewayGrant {
    token: String,
    expires_in: u64,
}

pub(crate) const REVISION: &str = "aura.model_revision";

pub(crate) fn same_allocation(a: &MachineInfo, b: &MachineInfo) -> bool {
    a.id == b.id
        && a.name == b.name
        && ["aura.owner", "aura.agent", "aura.generation"]
            .iter()
            .all(|&key| a.labels.contains_key(key) && a.labels.get(key) == b.labels.get(key))
}

pub(crate) fn revision(machine: &MachineInfo) -> CloudResult<u64> {
    let Some(value) = machine.labels.get(REVISION) else {
        return Ok(0);
    };
    value
        .parse::<u64>()
        .ok()
        .filter(|n| n.to_string() == *value)
        .ok_or_else(|| invalid("model"))
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Selection {
    Plan {
        revision: u64,
        ok: bool,
    },
    Gateway {
        revision: u64,
        token: String,
        expires_in: u64,
    },
}

impl Selection {
    fn validate(self, expected: u64, plan: bool) -> CloudResult<(u64, Option<BoxdToken>)> {
        let (revision, token) = match self {
            Self::Plan { revision, ok: true } if plan => (revision, None),
            Self::Gateway {
                revision,
                token,
                expires_in,
            } if !plan => (
                revision,
                Some(GatewayGrant { token, expires_in }.validate()?),
            ),
            _ => return Err(invalid("model")),
        };
        if revision != expected && Some(revision) != expected.checked_add(1) {
            return Err(invalid("model"));
        }
        Ok((revision, token))
    }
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

impl ManagedProvider {
    /// Legacy slots do not encode the account hash. Require both the fleet
    /// owner and the machine's owner label even for those names.
    pub(crate) fn model_owner(&self, view: &crate::fleet::MachineView) -> CloudResult<Owner> {
        let owner = self.auth.owner();
        let name = &view.machine.name;
        let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
        let valid_name = if name.starts_with("aura-vm-") {
            super::bootstrap::account_slot(&format!("aura-vm-{}", &hash[..32]), name)
        } else {
            name.starts_with("aura-")
                && name.len() <= 63
                && !name.ends_with('-')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if !matches!(owner, Owner::Zid { .. })
            || !valid_name
            || view.owner != hash[..8]
            || view.machine.labels.get(crate::names::LABEL_OWNER) != Some(&view.owner)
        {
            return Err(declined(
                Next::SignIn,
                "This VM's name or owner label does not match the ZID account signed in here.",
            ));
        }
        Ok(owner)
    }

    pub(crate) async fn plan(&self, name: &str, ask: PlanAsk<'_>) -> CloudResult<Value> {
        let owner = self.auth.owner();
        let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
        if !matches!(owner, Owner::Zid { .. })
            || !super::bootstrap::account_slot(&format!("aura-vm-{}", &hash[..32]), name)
        {
            return Err(declined(
                Next::SignIn,
                "This VM is not one of the machines of the ZID account signed in here.",
            ));
        }
        self.owner_plan(owner, ask).await
    }

    /// The grant of the one of `owner`'s accounts `ask`'s machine gets
    /// ([`Self::pick_account`]).
    pub(crate) async fn owner_plan(&self, owner: Owner, ask: PlanAsk<'_>) -> CloudResult<Value> {
        let kind = ask.kind;
        let unavailable = || {
            declined(
                Next::None,
                format!(
                    "No {} plan account is linked here for this VM's owner. Link one with `/login {}` or choose a Gateway model with `/model`.",
                    kind.label(),
                    kind.id()
                ),
            )
        };
        let source = VaultPlans::for_owner(Arc::clone(&self.auth), owner.clone());
        let account = self
            .pick_account(source.accounts(&owner, kind), ask)?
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
        grant.validate()
    }

    pub(crate) async fn select_model(
        &self,
        machine: &MachineInfo,
        expected: u64,
        plan: Option<Value>,
    ) -> CloudResult<(u64, Option<BoxdToken>)> {
        let mut body = binding(machine)?;
        let on_plan = plan.is_some();
        body["route"] = json!({"kind":"select", "revision":expected, "plan":plan});
        let response: Selection = self.request("model", &body).await?;
        response.validate(expected, on_plan)
    }
}

impl GatewayGrant {
    fn validate(self) -> CloudResult<BoxdToken> {
        if !(1..=900).contains(&self.expires_in)
            || self.token.split('.').count() != 3
            || !self.token.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        {
            return Err(invalid("model"));
        }
        Ok(BoxdToken::new(self.token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_requires_the_requested_grant_and_a_current_revision() {
        let valid = |reply, expected, plan| {
            serde_json::from_value::<Selection>(reply)
                .is_ok_and(|s| s.validate(expected, plan).is_ok())
        };
        let plan = json!({"revision":5,"ok":true});
        let gateway = json!({"revision":5,"token":"a.b.c","expires_in":60});
        assert!(valid(plan.clone(), 4, true));
        assert!(valid(gateway.clone(), 5, false));
        assert!(!valid(plan.clone(), 3, true));
        assert!(!valid(plan.clone(), 6, true));
        assert!(!valid(plan, 5, false));
        assert!(!valid(gateway, 5, true));
        assert!(!valid(json!({"ok":true}), 0, true));
        assert!(!valid(json!({"revision":0,"ok":false}), 0, true));
        assert!(!valid(json!({"revision":0,"ok":true}), u64::MAX, true));
        assert!(valid(
            json!({"revision":u64::MAX,"ok":true}),
            u64::MAX,
            true
        ));
    }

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
