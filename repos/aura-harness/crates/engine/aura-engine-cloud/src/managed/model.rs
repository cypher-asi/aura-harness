//! Only the selected account's inference grant goes to Aura API. Never put
//! it in a VM request, process config, boot event, or persisted fleet state.
use super::plan_account::PlanAsk;
use super::{invalid, CloudError, CloudResult, MachineInfo, ManagedProvider};
use crate::hub::plans::VaultPlans;
use crate::plans::PLAN_MARGIN_SECS;
use aura_config::BoxdToken;
use aura_core_auth::{Owner, ProviderKind};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

mod denial;

pub(super) fn reference(error: &Value) -> String {
    match error["request_id"].as_str() {
        Some(id)
            if id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            format!(", request {id}")
        }
        _ => String::new(),
    }
}

// The legacy code controls cleanup and retry. A known launch code adds
// detail but cannot change that decision or authorize displaying free text.
pub(super) fn refusal(action: &'static str, code: &str, error: &Value) -> CloudError {
    use aura_launch::wire::Code;
    let launch = error["launch_code"]
        .as_str()
        .map(Code::parse)
        .filter(Code::is_known);
    let origin = |code: &str| {
        let detail = launch
            .as_ref()
            .map_or_else(String::new, |cause| format!(" / {cause}"));
        format!("{code}{detail}{}", reference(error))
    };
    let advice = match (action, code) {
        ("select" | "bootstrap" | "list", "VM_SLOT_OCCUPIED") => return CloudError::SlotOccupied(origin(code).into()),
        ("bootstrap", "VM_START_UNCONFIRMED" | "VM_PLAN_UNCONFIRMED") => return CloudError::UnconfirmedBootstrap(format!("cleanup could not be confirmed ({})", origin(code))),
        ("select" | "bootstrap", "VM_CAPACITY_EXHAUSTED") => "No authorized cloud VM slot is available. Existing assignments are unchanged. Ask an administrator for capacity.",
        ("bootstrap", "VM_CLAIM_FAILED") => "Node claim failed. VM removed.",
        ("bootstrap", "VM_START_FAILED" | "VM_PLAN_SETUP" | "VM_PLAN_ATTACHMENT" | "VM_PLAN_CLAIM") => "VM removed.",
        ("bootstrap", "VM_PLAN_INVALID") => "Reconnect the selected plan.",
        ("bootstrap", "VM_REQUEST_INVALID" | "VM_STATUS_UNAVAILABLE" | "VM_RELEASE_CHANGED") => "Check the selected VM release and status.",
        ("model", "VM_MODEL_DENIED") => {
            let reason = format!("{} {}.", denial::advice(error), origin(code));
            if error["model_reason"] == "revision_changed" && error["launch_code"] == "MODEL_ACCESS" {
                return CloudError::StaleModelRevision(reason);
            }
            return CloudError::VmRefused { action, reason: reason.into() };
        }
        (_, "VM_ACCESS_DENIED" | "VM_ACCESS_UNAVAILABLE") => "Check account authorization for cloud VMs.",
        (_, "FLEET_REFUSED") if launch.is_some() || !reference(error).is_empty() => "Check VM status before another launch.",
        _ => return CloudError::FleetDenied(action),
    };
    CloudError::VmRefused {
        action,
        reason: format!("{}. {advice}", origin(code)).into(),
    }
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
        Some(("grok", id)) if valid(id) => Ok(Some(ProviderKind::Grok)),
        None if model != "gate" && valid(model) => Ok(None),
        _ => Err(CloudError::ManagedModel(
            "Choose a ChatGPT, Claude, Grok, or Aura Gateway model for this managed VM.".into(),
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
        let owner = self.owner();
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
            return Err(CloudError::ManagedModel(
                "Managed VM owner mismatch. Check your ZID account.".into(),
            ));
        }
        Ok(owner)
    }

    pub(crate) async fn plan(&self, name: &str, ask: PlanAsk<'_>) -> CloudResult<Value> {
        let owner = self.owner();
        let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
        if !matches!(owner, Owner::Zid { .. })
            || !super::bootstrap::account_slot(&format!("aura-vm-{}", &hash[..32]), name)
        {
            return Err(CloudError::Auth(
                "Managed VM owner changed. Restart placement.".into(),
            ));
        }
        self.owner_plan(owner, ask).await
    }

    /// The grant of the one of `owner`'s accounts `ask`'s machine gets
    /// ([`Self::pick_account`]).
    pub(crate) async fn owner_plan(&self, owner: Owner, ask: PlanAsk<'_>) -> CloudResult<Value> {
        let kind = ask.kind;
        let unavailable = || {
            CloudError::ManagedModel(format!(
                "No usable {} plan for this VM. Sign in with /login {} or select a Gateway model.",
                kind.label(),
                kind.id()
            ))
        };
        if self.grant.is_some() {
            return Err(unavailable());
        }
        let source = VaultPlans::for_owner(Arc::clone(&self.auth), owner.clone());
        let account = self
            .pick_account(source.accounts(&owner, kind), ask)?
            .ok_or_else(unavailable)?;
        let credential = source
            .account_credential(&owner, kind, &account.id, PLAN_MARGIN_SECS)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        if self.owner() != owner {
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
        plan: Option<&Value>,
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
            ("grok/grok-4.7", Some(ProviderKind::Grok)),
            ("claude-sonnet-4-6", None),
        ] {
            assert_eq!(plan_for(id).unwrap(), kind);
        }
        for id in [
            "",
            "gate",
            "local/small",
            "chatgpt/",
            "grok/",
            "other/model",
            "claude/a\n",
        ] {
            assert!(plan_for(id).is_err());
        }
    }
}
