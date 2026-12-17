//! A machine authenticates independently of its claim. Read authority from the
//! retained allocation, never from the echo in a grant request. Probe the node's
//! immutable seed receipt, not a writable checkout (which has no trusted origin).
use super::*;
use crate::{
    cloud_hubs::recovery::Allocation,
    config::{is_sha256, Secret},
    github::flow::{PROJECT, PROJECT_ID},
};
use aura_hub_client::github::TokenAccess;
use axum::{
    body::Bytes,
    http::{header, HeaderMap},
};
use serde::Serialize;
use std::sync::Arc;

pub(super) const HASH: &str = "aura.recovery";
const PATH: &str = "/v1/cloud/recovery/grant";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    tenant: String,
    node: String,
    generation: String,
    members: [String; 1],
    repository_id: u64,
    repository: String,
}
impl Allocation {
    fn binding(&self) -> Result<Binding, Error> {
        let label = |k| self.slot.labels.get(k).cloned().ok_or(Error::Fleet);
        Ok(Binding {
            tenant: format!("{}:{}", self.tenant.org_id, self.tenant.user_id),
            node: self.slot.name.clone(),
            generation: label(GENERATION)?,
            members: [label("aura.agent")?],
            repository_id: PROJECT_ID,
            repository: PROJECT.into(),
        })
    }
    pub(super) async fn live(&self, hubs: &CloudHubs) -> Result<(), Error> {
        let (vm, id) = hubs
            .boxd
            .runner_instance(&self.slot.name)
            .await
            .map_err(|_| Error::Fleet)?;
        verify(&vm, &self.slot)?;
        if id != self.instance
            || vm.status != VmStatus::Running
            || !hubs
                .makings
                .vm_slots(self.tenant)
                .await?
                .iter()
                .any(|r| matches_slot(r, &self.slot))
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }
    pub(super) async fn seeded(&self, hubs: &CloudHubs) -> Result<String, Error> {
        let seed = hubs.recovery.seed.as_ref().ok_or(Error::Fleet)?;
        let out = hubs
            .boxd
            .exec(
                &self.instance,
                "sudo -n /usr/local/libexec/aura-recovery-probe",
                None,
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| Error::Fleet)?;
        if !out.success() || out.stdout.len() > 4096 {
            return Err(Error::Fleet);
        }
        let proof: Proof = serde_json::from_slice(&out.stdout).map_err(|_| Error::Fleet)?;
        let expected = json!({"commit":seed.commit,"branch":seed.branch,"size":seed.size,"digest":seed.digest,"grant":self.seed_grant});
        if proof.node != self.slot.name
            || proof.member != seed.member
            || proof.seed != expected
            || !is_sha256(&proof.claim)
        {
            return Err(Error::Fleet);
        }
        Ok(proof.claim)
    }

    async fn persist(&self, hubs: &CloudHubs) -> Result<(), Error> {
        let receipt = Receipt {
            version: 1,
            instance: self.instance.clone(),
            slot: self.slot.clone(),
            seed_grant: self.seed_grant.clone(),
            enrollment: enrollment(hubs)?,
        };
        let data = serde_json::to_string(&receipt).map_err(|_| Error::Fleet)?;
        if !hubs
            .makings
            .attach_recovery(
                self.tenant,
                &self.slot.name,
                &self.binding()?.generation,
                &data,
            )
            .await?
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    node: String,
    member: String,
    claim: String,
    seed: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    version: u8,
    instance: String,
    slot: NewHubVm,
    seed_grant: String,
    enrollment: String,
}

fn enrollment(hubs: &CloudHubs) -> Result<String, Error> {
    let seed = hubs.recovery.seed.as_ref().ok_or(Error::Fleet)?;
    let bytes = serde_json::to_vec(&(seed, PROJECT_ID, PROJECT, &hubs.api_origin))
        .map_err(|_| Error::Fleet)?;
    Ok(blake3::hash(&bytes).to_string())
}

pub(super) async fn load(hubs: &CloudHubs) -> Result<Allocation, Error> {
    let seed = hubs.recovery.seed.as_ref().ok_or(Error::Fleet)?;
    let tenant = aura_db::Tenant {
        org_id: seed.org,
        user_id: seed.user,
    };
    let slots = hubs.makings.vm_slots(tenant).await?;
    let row = slots
        .iter()
        .find(|r| {
            r.binding
                .as_ref()
                .is_some_and(|(member, _)| member == &seed.member)
        })
        .or_else(|| slots.iter().find(|r| r.binding.is_none()))
        .ok_or(Error::Fleet)?;
    let allocation = original(hubs, tenant, &row.machine, &row.generation).await?;
    if !matches_slot(row, &allocation.slot) {
        return Err(Error::Fleet);
    }
    Ok(allocation)
}

fn matches_slot(row: &aura_db::VmSlot, slot: &NewHubVm) -> bool {
    row.machine == slot.name
        && slot.labels.get(GENERATION) == Some(&row.generation)
        && row.binding.as_ref().is_none_or(|(member, install)| {
            slot.labels.get("aura.agent") == Some(member)
                && slot.labels.get("aura.install") == Some(install)
        })
}

pub(super) async fn original(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    name: &str,
    generation: &str,
) -> Result<Allocation, Error> {
    let seed = hubs.recovery.seed.as_ref().ok_or(Error::Fleet)?;
    if seed.org != tenant.org_id || seed.user != tenant.user_id {
        return Err(Error::Fleet);
    }
    let data = hubs
        .makings
        .read_recovery(tenant, name, generation)
        .await?
        .ok_or(Error::Fleet)?;
    let r: Receipt = serde_json::from_str(&data).map_err(|_| Error::Fleet)?;
    if r.version != 1
        || r.enrollment != enrollment(hubs)?
        || r.instance.is_empty()
        || !is_sha256(&r.seed_grant)
        || r.slot.name != name
        || r.slot.labels.get(GENERATION).map(String::as_str) != Some(generation)
        || r.slot.labels.get("aura.agent") != Some(&seed.member)
        || !r.slot.labels.get(HASH).is_some_and(|v| is_sha256(v))
    {
        return Err(Error::Fleet);
    }
    Ok(Allocation {
        tenant,
        slot: r.slot,
        instance: r.instance,
        seed_grant: r.seed_grant,
    })
}

pub(super) fn prepare(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    slot: &mut NewHubVm,
) -> Result<Option<Secret>, Error> {
    let Some(seed) = &hubs.recovery.seed else {
        return Ok(None);
    };
    if seed.org != tenant.org_id
        || seed.user != tenant.user_id
        || slot.labels.get("aura.agent") != Some(&seed.member)
    {
        return Ok(None);
    }
    let secret = bootstrap::token()?;
    slot.labels.insert(
        HASH.into(),
        blake3::hash(secret.as_bytes()).to_hex().to_string(),
    );
    Ok(Some(Secret::new(secret)))
}

pub(super) async fn provision(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    slot: &NewHubVm,
    id: &str,
    account: &Account,
    receipt: &Value,
) -> Result<(), Error> {
    let Some(secret) = &account.recovery else {
        return Ok(());
    };
    let node_token = receipt["node_token"].as_str().ok_or(Error::Fleet)?;
    provision_with(hubs, tenant, slot, id, secret, node_token).await
}

/// Hand `secret` to the machine `id` and record its assignment, bound to
/// the hash of its node bearer.
async fn provision_with(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    slot: &NewHubVm,
    id: &str,
    secret: &Secret,
    node_token: &str,
) -> Result<(), Error> {
    let origin = reqwest::Url::parse(&hubs.api_origin).map_err(|_| Error::Fleet)?;
    if origin.scheme() != "https"
        || origin.origin().ascii_serialization() != hubs.api_origin.trim_end_matches('/')
    {
        return Err(Error::Fleet);
    }
    let allocation = Allocation {
        tenant,
        slot: slot.clone(),
        instance: id.into(),
        seed_grant: blake3::hash(format!("Bearer {node_token}").as_bytes()).to_string(),
    };
    allocation.live(hubs).await?;
    let config = json!({"endpoint":format!("{}{PATH}",origin.origin().ascii_serialization()),"secret":secret.expose(),"binding":allocation.binding()?});
    let out = hubs
        .boxd
        .exec(
            id,
            "sudo -n /usr/local/libexec/aura-recovery-provision",
            Some(config.to_string().into_bytes()),
            Duration::from_secs(5),
        )
        .await
        .map_err(|_| Error::Fleet)?;
    if !out.success() {
        return Err(Error::Fleet);
    }
    allocation.live(hubs).await?;
    allocation.persist(hubs).await
}

pub(in crate::routes) mod launched;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Checkpoint,
    Restore,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    binding: Binding,
    operation: Operation,
}

pub(in crate::routes) async fn grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    let hubs = configured(&state)?;
    let a = load(hubs).await?;
    let (binding, access) = authenticate(&a, &headers, &body)?;
    a.live(hubs).await?;
    let claim = a.seeded(hubs).await?;
    let github = state.github.as_ref().ok_or(Error::Fleet)?;
    let link = state
        .github_links
        .get(a.tenant)
        .await?
        .ok_or(Error::Fleet)?;
    let minted = github
        .recovery_token(&link, access)
        .await
        .map_err(|_| Error::Fleet)?;
    let now = (hubs.clock)();
    if a.seeded(hubs).await.ok().as_ref() != Some(&claim)
        || load(hubs).await.ok().as_ref() != Some(&a)
        || a.live(hubs).await.is_err()
        || state
            .github_links
            .get(a.tenant)
            .await
            .ok()
            .flatten()
            .as_ref()
            != Some(&link)
        || minted.token.expose().is_empty()
        || !short_lived(now, minted.expires_at_ms)
    {
        github.revoke_quietly(&minted.token).await;
        return Err(Error::Fleet);
    }
    // GitHub installation tokens have a provider-fixed one hour lifetime.
    // The broker enforces the shorter deadline independently of revocation.
    let expires_at = (minted.expires_at_ms / 1000).min(now.unsigned_abs() / 1000 + 120);
    let response =
        private(&json!({"binding":binding,"token":minted.token.expose(),"expires_at":expires_at}));
    let github = Arc::clone(github);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        github.revoke_quietly(&minted.token).await;
    });
    Ok(response)
}

fn authenticate(
    a: &Allocation,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(Binding, TokenAccess), Error> {
    let mut auth = headers.get_all(header::AUTHORIZATION).iter();
    let secret = auth
        .next()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| is_sha256(v))
        .ok_or(Error::Fleet)?;
    let hash = blake3::Hash::from_hex(a.slot.labels.get(HASH).ok_or(Error::Fleet)?)
        .map_err(|_| Error::Fleet)?;
    if auth.next().is_some() || blake3::hash(secret.as_bytes()) != hash {
        return Err(Error::Fleet);
    }
    let ask: Ask = serde_json::from_slice(body).map_err(|_| Error::Fleet)?;
    let binding = a.binding()?;
    if ask.binding != binding {
        return Err(Error::Fleet);
    }
    let access = match ask.operation {
        Operation::Checkpoint => TokenAccess::Member,
        Operation::Restore => TokenAccess::Read,
    };
    Ok((binding, access))
}

fn short_lived(now: i64, end: u64) -> bool {
    u64::try_from(now)
        .is_ok_and(|now| end / 1000 > now / 1000 && end <= now.saturating_add(3_600_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn allocation() -> Allocation {
        let secret = "a".repeat(64);
        Allocation {
            instance: "instance".into(),
            seed_grant: "b".repeat(64),
            tenant: aura_db::Tenant {
                user_id: aura_db::Uuid::nil(),
                org_id: aura_db::Uuid::nil(),
            },
            slot: NewHubVm {
                name: "node".into(),
                size: "2x8".into(),
                labels: [
                    (GENERATION.into(), "c".repeat(64)),
                    ("aura.agent".into(), "d".repeat(64)),
                    (HASH.into(), blake3::hash(secret.as_bytes()).to_string()),
                ]
                .into(),
            },
        }
    }
    #[test]
    fn authenticates_only_machine_and_exact_assignment() {
        let a = allocation();
        let mut headers = HeaderMap::new();
        let binding = a.binding().unwrap();
        let ask = |b: &Value, op: &str| json!({"binding":b,"operation":op}).to_string();
        let binding = json!(binding);
        let body = ask(&binding, "checkpoint");
        for bad in [
            None,
            Some(a.seed_grant.as_str()),
            Some(&a.slot.labels[HASH]),
        ] {
            if let Some(v) = bad {
                headers.insert(
                    header::AUTHORIZATION,
                    format!("Bearer {v}").parse().unwrap(),
                );
            }
            assert!(authenticate(&a, &headers, body.as_bytes()).is_err());
        }
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", "a".repeat(64)).parse().unwrap(),
        );
        for (op, access) in [
            ("checkpoint", TokenAccess::Member),
            ("restore", TokenAccess::Read),
        ] {
            assert_eq!(
                authenticate(&a, &headers, ask(&binding, op).as_bytes())
                    .unwrap()
                    .1,
                access
            );
        }
        for (key, value) in [
            ("members", json!([])),
            ("members", json!(["d".repeat(64), "d".repeat(64)])),
            ("node", json!("other")),
            ("tenant", json!("other")),
            ("generation", json!("e".repeat(64))),
            ("repository_id", json!(99)),
            ("repository", json!("o/r")),
            ("caller", json!(true)),
        ] {
            let mut changed = binding.clone();
            changed[key] = value;
            assert!(authenticate(&a, &headers, ask(&changed, "checkpoint").as_bytes()).is_err());
        }
        assert!(authenticate(&a, &headers, ask(&binding, "land").as_bytes()).is_err());
    }
    #[test]
    fn requires_current_provider_token_within_one_hour() {
        assert!(short_lived(1_234, 121_234));
        for expiry in [0, 1_234, 1_999, 3_601_235, u64::MAX] {
            assert!(!short_lived(1_234, expiry));
        }
    }
}
