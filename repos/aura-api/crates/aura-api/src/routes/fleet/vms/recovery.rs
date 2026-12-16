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

const HASH: &str = "aura.recovery";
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
            || hubs.makings.account_vm(self.tenant).await?
                != Some((self.slot.name.clone(), self.binding()?.generation))
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }
    pub(super) async fn seeded(&self, hubs: &CloudHubs) -> Result<(), Error> {
        let seed = hubs.recovery.seed.as_ref().ok_or(Error::Fleet)?;
        let headers = format!(
            "Authorization: Bearer {}\nx-aura-commit: {}\nx-aura-branch: {}\n\
             x-aura-size: {}\nx-aura-digest: {}\n",
            self.node_token.expose(),
            seed.commit,
            seed.branch,
            seed.size,
            seed.digest
        );
        // Only a completed matching session returns 204 and the selected commit.
        let probe = "/usr/bin/curl -q --noproxy '*' -s --max-time 4 -H @- -o /dev/null \
                     -w '%{http_code}:%header{x-aura-commit}' http://127.0.0.1:8080/v1/workspace/seed";
        let out = hubs
            .boxd
            .exec(
                &self.instance,
                probe,
                Some(headers.into_bytes()),
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| Error::Fleet)?;
        if !out.success() || out.stdout != format!("204:{}", seed.commit).as_bytes() {
            return Err(Error::Fleet);
        }
        Ok(())
    }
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
        node_token: Secret::new(receipt["node_token"].as_str().ok_or(Error::Fleet)?),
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
    *hubs.recovery.allocation.lock().map_err(|_| Error::Fleet)? = Some(Arc::new(allocation));
    Ok(())
}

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
    let a = hubs
        .recovery
        .allocation
        .lock()
        .map_err(|_| Error::Fleet)?
        .clone()
        .ok_or(Error::Fleet)?;
    let (binding, access) = authenticate(&a, &headers, &body)?;
    a.live(hubs).await?;
    a.seeded(hubs).await?;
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
    if a.seeded(hubs).await.is_err()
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
            node_token: Secret::new("b".repeat(64)),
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
            Some(a.node_token.expose()),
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
