//! A model revision is not a VM generation. Boxd's expected spec is the
//! serialization point across API processes. Every contender stages its own
//! private, inert secret so a stale writer can't overwrite a winner's grant.
//! After a partial commit the hub must read the new revision and select again;
//! never roll the allocation back, re-claim the node or touch the workspace.
use super::*;

type Labels = BTreeMap<String, String>;
pub(super) const REVISION: &str = "aura.model_revision";
const NONCE: &str = "aura.model_nonce";
/// What the node's own CLI says `node claim` takes. Fixed text: nothing of
/// the request reaches the guest, and printing help changes nothing there.
const PROBE: &str = "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim -h";
const UPDATE: &str =
    "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin --model-only";
/// The flag of [`UPDATE`] a node build must list in its help.
const MODEL_ONLY: &[u8] = b"--model-only";

pub(super) struct Target<'a> {
    pub(super) diagnostic: &'a mut Diagnostic,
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
    pub(super) async fn select(
        &mut self,
        revision: u64,
        plan: Option<&Plan>,
    ) -> Result<u64, Error> {
        self.diagnostic.operation = Some("revision");
        let expected = self.vm.labels.get(REVISION).map_or("0", String::as_str);
        if expected != revision.to_string() {
            return Err(Error::Fleet);
        }
        self.diagnostic.operation = Some("attachment");
        let old = attachment(&self.account.owner, &self.vm.labels)?;
        if old.is_none() && plan.is_none() && revision == 0 {
            // No plan capability to withdraw on a Gateway-only legacy node.
            return Ok(0);
        }
        let next = revision.checked_add(1).ok_or(Error::Fleet)?;
        self.supported().await?;
        self.diagnostic.operation = Some("grant_labels");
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

    /// Refuse, before anything changes, a machine whose node build has no
    /// model-only claim. A launch pins its node, so a machine made from an
    /// older image never learns it; [`Self::replace`] would withdraw the
    /// launch's plan secret, the update would then fail, and the machine
    /// would be left with no plan and a launch record naming a secret that
    /// is gone. Stage `model_node` says the node is too old; a probe that
    /// could not run stays `model_plan`, since it says nothing of the node.
    async fn supported(&mut self) -> Result<(), Error> {
        self.diagnostic.operation = Some("node_probe");
        let help = self
            .hubs
            .boxd
            .exec(self.instance, PROBE, None, Duration::from_secs(5))
            .await
            .map_err(|_| Error::Fleet)?;
        if help.exit_code != 0 {
            self.diagnostic.exit_code = Some(help.exit_code);
            return Err(Error::Fleet);
        }
        if !help
            .stdout
            .windows(MODEL_ONLY.len())
            .any(|part| part == MODEL_ONLY)
        {
            self.diagnostic.stage = "model_node";
            return Err(Error::Fleet);
        }
        Ok(())
    }

    async fn replace(
        &mut self,
        plan: Option<&Plan>,
        old: Option<&str>,
        new: Option<&str>,
        labels: &Labels,
    ) -> Result<(), Error> {
        let boxd = &self.hubs.boxd;
        if let (Some(plan), Some(name)) = (plan, new) {
            self.diagnostic.operation = Some("stage_secret");
            boxd.set_plan_secret(plan.kind(), name, "inactive")
                .await
                .map_err(|_| Error::Fleet)?;
        }
        self.diagnostic.operation = Some("switch_plan");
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
        self.diagnostic.operation = Some("remove_old");
        if let Some(name) = old {
            boxd.remove_plan_secret(name)
                .await
                .map_err(|_| Error::Fleet)?;
        }
        Ok(())
    }

    async fn refresh(&mut self, revision: u64, plans: &[Value]) -> Result<(), Error> {
        let input = json!({"node_id":self.vm.name,"owner":self.account.owner,"revision":revision,"plans":plans});
        self.diagnostic.operation = Some("node_exec");
        let reply = self
            .hubs
            .boxd
            .exec(
                self.instance,
                UPDATE,
                Some(input.to_string().into_bytes()),
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| Error::Fleet)?;
        if reply.exit_code != 0 {
            // The command refused or failed; its streams are never logged.
            self.diagnostic.operation = Some("node_exit");
            self.diagnostic.exit_code = Some(reply.exit_code);
            return Err(Error::Fleet);
        }
        self.diagnostic.operation = Some("node_ack");
        if reply.stdout.len() > 1024
            || serde_json::from_slice::<Value>(&reply.stdout).ok()
                != Some(json!({"revision":revision}))
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    async fn confirm(&mut self, labels: &Labels) -> Result<(), Error> {
        self.diagnostic.operation = Some("confirm");
        let (vm, id) = current(self.hubs, self.account)
            .await?
            .ok_or(Error::Fleet)?;
        if id != self.instance || &vm.labels != labels || vm.status != VmStatus::Running {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    async fn activate(&mut self, plan: &Plan, name: &str, labels: &Labels) -> Result<(), Error> {
        let boxd = &self.hubs.boxd;
        self.diagnostic.operation = Some("grant_access");
        let access = plan.access()?;
        self.diagnostic.operation = Some("activate");
        if boxd
            .set_plan_secret(plan.kind(), name, access)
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

    pub(super) async fn renew(&mut self, generation: &str, plan: &Plan) -> Result<Value, Error> {
        self.diagnostic.operation = Some("legacy_binding");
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
