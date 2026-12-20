//! A model revision is not a VM generation. Boxd's expected spec is the
//! serialization point across API processes. Every contender stages its own
//! private, inert secret so a stale writer can't overwrite a winner's grant.
//! After a partial commit the hub must read the new revision and select again;
//! never roll the allocation back, re-claim the node or touch the workspace.
use super::*;

type Labels = BTreeMap<String, String>;
pub(super) const REVISION: &str = "aura.model_revision";
const NONCE: &str = "aura.model_nonce";

pub(super) struct Target<'a> {
    pub(super) hubs: &'a CloudHubs,
    pub(super) account: &'a Account,
    pub(super) vm: &'a Vm,
    pub(super) instance: &'a str,
}

pub(super) fn attachment(owner: &str, labels: &Labels) -> Result<Option<String>, Error> {
    let kind = match labels.get(PLAN).map(String::as_str) {
        None if !labels.contains_key(ACCOUNT) => return Ok(None),
        Some("claude") => ManagedPlan::Claude,
        Some("chatgpt") => ManagedPlan::Chatgpt,
        _ => return Err(Error::Fleet),
    };
    let generation = labels.get(GENERATION).ok_or(Error::Fleet)?;
    let name = match (labels.get(REVISION), labels.get(NONCE)) {
        (None, None) => secret_name(owner, generation, kind),
        (Some(_), Some(nonce)) if crate::config::is_sha256(nonce) => {
            secret_name(owner, &format!("{generation}:{nonce}"), kind)
        }
        _ => return Err(Error::Fleet),
    };
    Ok(Some(name))
}

fn next_labels(vm: &Vm, revision: u64, plan: Option<&Plan>) -> Result<Labels, Error> {
    let mut labels = vm.labels.clone();
    labels.remove(PLAN);
    labels.remove(ACCOUNT);
    labels.remove(NONCE);
    labels.insert(REVISION.into(), revision.to_string());
    if let Some(plan) = plan {
        let generation = labels.get(GENERATION).ok_or(Error::Fleet)?;
        let grant = plan.launch_labels(generation).ok_or(Error::Fleet)?;
        labels.extend(grant);
        let nonce = blake3::hash(aura_db::Uuid::now_v7().as_bytes());
        labels.insert(NONCE.into(), nonce.to_string());
    }
    Ok(labels)
}

impl Target<'_> {
    pub(super) async fn select(&self, revision: u64, plan: Option<&Plan>) -> Result<u64, Error> {
        let expected = self.vm.labels.get(REVISION).map_or("0", String::as_str);
        if expected != revision.to_string() {
            return Err(Error::Fleet);
        }
        let old = attachment(&self.account.owner, &self.vm.labels)?;
        if old.is_none() && plan.is_none() && revision == 0 {
            // No plan capability to withdraw on a Gateway-only legacy node.
            return Ok(0);
        }
        let next = revision.checked_add(1).ok_or(Error::Fleet)?;
        let labels = next_labels(self.vm, next, plan)?;
        let new = attachment(&self.account.owner, &labels)?;
        self.replace(plan, old.as_deref(), new.as_deref(), &labels)
            .await?;
        let templates: Vec<_> = plan
            .zip(new.as_deref())
            .map(|(p, name)| p.template(name))
            .into_iter()
            .collect();
        self.refresh(next, &templates).await?;
        if let (Some(plan), Some(name)) = (plan, new) {
            self.activate(plan, &name, &labels).await?;
        } else {
            self.confirm(&labels).await?;
        }
        Ok(next)
    }

    async fn replace(
        &self,
        plan: Option<&Plan>,
        old: Option<&str>,
        new: Option<&str>,
        labels: &Labels,
    ) -> Result<(), Error> {
        let boxd = &self.hubs.boxd;
        if let (Some(plan), Some(name)) = (plan, new) {
            boxd.set_plan_secret(plan.kind(), name, "inactive")
                .await
                .map_err(|_| Error::Fleet)?;
        }
        if boxd
            .switch_plan(self.instance, &self.vm.labels, labels, old, new)
            .await
            .is_err()
        {
            // An uncertain update may already have attached the inert name.
            if let Some(name) = new {
                boxd.remove_plan_secret(name)
                    .await
                    .map_err(|_| Error::Fleet)?;
            }
            return Err(Error::Fleet);
        }
        if let Some(name) = old {
            boxd.remove_plan_secret(name)
                .await
                .map_err(|_| Error::Fleet)?;
        }
        Ok(())
    }

    async fn refresh(&self, revision: u64, plans: &[Value]) -> Result<(), Error> {
        let input = json!({"node_id":self.vm.name,"owner":self.account.owner,"revision":revision,"plans":plans});
        let reply = self
            .hubs
            .boxd
            .exec(
                self.instance,
                "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin --model-only",
                Some(input.to_string().into_bytes()),
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| Error::Fleet)?;
        if reply.exit_code != 0
            || reply.stdout.len() > 1024
            || serde_json::from_slice::<Value>(&reply.stdout).ok()
                != Some(json!({"revision":revision}))
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    async fn confirm(&self, labels: &Labels) -> Result<(), Error> {
        let (vm, id) = current(self.hubs, self.account)
            .await?
            .ok_or(Error::Fleet)?;
        if id != self.instance || &vm.labels != labels || vm.status != VmStatus::Running {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    async fn activate(&self, plan: &Plan, name: &str, labels: &Labels) -> Result<(), Error> {
        let boxd = &self.hubs.boxd;
        if boxd
            .set_plan_secret(plan.kind(), name, plan.access()?)
            .await
            .is_err()
            || self.confirm(labels).await.is_err()
        {
            boxd.remove_plan_secret(name)
                .await
                .map_err(|_| Error::Fleet)?;
            return Err(Error::Fleet);
        }
        Ok(())
    }

    pub(super) async fn renew(&self, generation: &str, plan: &Plan) -> Result<Value, Error> {
        if !self.vm.has_label(PLAN, plan.kind().id())
            || !self.vm.has_label(ACCOUNT, &plan.binding(generation)?)
        {
            return Err(Error::Fleet);
        }
        let name = secret_name(&self.account.owner, generation, plan.kind());
        self.activate(plan, &name, &self.vm.labels).await?;
        Ok(json!({"ok":true}))
    }
}
