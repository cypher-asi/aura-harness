//! Selection is a hint. Bootstrap repeats it and commits a unique reservation
//! before create. Never infer availability from power state or reuse a name.
use super::*;
use aura_db::{Tenant, VmSlot};

impl Bootstrap {
    pub(super) async fn launch(
        self,
        state: &AppState,
        hubs: &CloudHubs,
        tenant: Tenant,
        mut account: Account,
        diagnostic: &mut Diagnostic,
    ) -> Result<Value, Error> {
        diagnostic.stage = "image_selection";
        let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
        // A stale primary pin is an occupied target, not a request for more quota.
        diagnostic.stage = "reservation_occupied";
        if self.name == account.name && hubs.makings.account_vm(tenant).await?.is_some() {
            return Err(Error::Fleet);
        }
        account
            .choose(hubs, tenant, &self.agent, diagnostic)
            .await?;
        account.validate_pin(&self.owner, &self.name, &self.sha256, &image, diagnostic)?;
        diagnostic.stage = "slot_validation";
        account.plan = self.plan;
        let mut slot = account.slot(&self.agent, &self.install, &image)?;
        account.recovery = recovery::prepare(hubs, tenant, &mut slot)?;
        launch(hubs, tenant, &account, slot, &image, diagnostic).await
    }
}

impl Account {
    pub(super) async fn selection(
        &mut self,
        state: &AppState,
        hubs: &CloudHubs,
        tenant: Tenant,
        agent: Option<&str>,
        diagnostic: &mut Diagnostic,
    ) -> Result<Value, Error> {
        if let Some(agent) = agent {
            self.choose(hubs, tenant, agent, diagnostic).await?;
        }
        diagnostic.stage = "image_selection";
        let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
        Ok(
            json!({"name":self.name,"build":image.build,"commit":image.commit,"sha256":image.sha256}),
        )
    }

    fn numbered(&self, n: i16) -> String {
        if n == 0 {
            self.name.clone()
        } else {
            format!("{}-{n}", self.name)
        }
    }

    fn bind(mut self, row: VmSlot) -> Result<Self, Error> {
        if row.machine != self.numbered(row.ordinal)
            && !(row.ordinal == 0 && row.machine.starts_with("aura-agent-"))
        {
            return Err(Error::Fleet);
        }
        self.name = row.machine;
        self.ordinal = row.ordinal;
        self.generation = Some(row.generation);
        self.binding = row.binding;
        Ok(self)
    }

    pub(super) async fn target(
        self,
        hubs: &CloudHubs,
        t: Tenant,
        name: &str,
    ) -> Result<Self, Error> {
        let rows = hubs.makings.vm_slots(t).await?;
        match rows.into_iter().find(|r| r.machine == name) {
            Some(row) => self.bind(row),
            None if name == self.name => Ok(self),
            None => Err(Error::Fleet),
        }
    }

    pub(super) async fn reserved(self, hubs: &CloudHubs, t: Tenant) -> Result<Self, Error> {
        match hubs
            .makings
            .vm_slots(t)
            .await?
            .into_iter()
            .find(|r| r.ordinal == 0)
        {
            Some(row) => self.bind(row),
            None => Ok(self),
        }
    }

    // Occupancy only: never turn provider labels into a binding or recovery proof.
    async fn unenrolled_member(
        &self,
        hubs: &CloudHubs,
        t: Tenant,
        row: &VmSlot,
    ) -> Result<String, Error> {
        let read = || hubs.boxd.runner_instance(&row.machine);
        let (vm, id) = read().await.map_err(|_| Error::Fleet)?;
        self.verify(&vm)?;
        let agent = vm.labels.get("aura.agent").ok_or(Error::Fleet)?;
        let install = vm.labels.get("aura.install").ok_or(Error::Fleet)?;
        Self::validate_member(agent, install)?;
        if id.trim().is_empty() || vm.labels.contains_key(recovery::HASH) {
            return Err(Error::Fleet);
        }
        let (again, instance) = read().await.map_err(|_| Error::Fleet)?;
        self.verify(&again)?;
        if id != instance
            || vm.labels != again.labels
            || !hubs.makings.vm_slots(t).await?.iter().any(|r| {
                r.ordinal == 0
                    && r.machine == row.machine
                    && r.generation == row.generation
                    && r.binding.is_none()
            })
            || hubs
                .makings
                .read_recovery(t, &row.machine, &row.generation)
                .await?
                .is_some()
        {
            return Err(Error::Fleet);
        }
        Ok(agent.clone())
    }

    async fn prior_member(
        &self,
        hubs: &CloudHubs,
        t: Tenant,
        row: &VmSlot,
    ) -> Result<String, Error> {
        if let Some((agent, _)) = &row.binding {
            return Ok(agent.clone());
        }
        if row.ordinal != 0 || !crate::config::is_sha256(&row.generation) {
            return Err(Error::Fleet);
        }
        let account = Self {
            name: self.name.clone(),
            user: self.user.clone(),
            owner: self.owner.clone(),
            generation: None,
            binding: None,
            ordinal: 0,
            plan: None,
            recovery: None,
        }
        .bind(row.clone())?;
        // A present but unreadable or conflicting receipt must never fall back.
        if hubs
            .makings
            .read_recovery(t, &row.machine, &row.generation)
            .await?
            .is_none()
        {
            return account.unenrolled_member(hubs, t, row).await;
        }
        let original = recovery::original(hubs, t, &row.machine, &row.generation).await?;
        if diagnostics::check_snapshot(hubs, t, &account).await? != diagnostics::Comparison::Match {
            return Err(Error::Fleet);
        }
        original
            .slot
            .labels
            .get("aura.agent")
            .cloned()
            .ok_or(Error::Fleet)
    }

    pub(super) async fn choose(
        &mut self,
        hubs: &CloudHubs,
        t: Tenant,
        agent: &str,
        d: &mut Diagnostic,
    ) -> Result<(), Error> {
        d.stage = "slot_validation";
        if !crate::config::is_sha256(agent) {
            return Err(Error::Fleet);
        }
        let rows = hubs.makings.vm_slots(t).await?;
        for row in &rows {
            d.stage = "reservation_occupied";
            d.vm = Some(row.machine.clone());
            if self.prior_member(hubs, t, row).await? == agent {
                d.stage = "member_placed";
                return Err(Error::Fleet);
            }
        }
        d.vm = None;
        d.stage = "capacity";
        let grants = hubs.makings.vm_grants(t).await?;
        let n = std::iter::once(0)
            .chain(grants)
            .find(|n| !rows.iter().any(|r| r.ordinal == *n))
            .ok_or(Error::Fleet)?;
        self.name = self.numbered(n);
        self.ordinal = n;
        d.vm = Some(self.name.clone());
        Ok(())
    }
}

pub(in crate::routes::fleet) async fn inventory(
    hubs: &CloudHubs,
    t: Tenant,
    subject: &str,
) -> Result<Vec<Value>, Error> {
    let account = || Account::new(t.user_id.to_string(), subject);
    let rows = hubs.makings.vm_slots(t).await?;
    let mut result = Vec::new();
    if !rows.iter().any(|r| r.ordinal == 0) {
        if let Some((vm, _)) = current(hubs, &account()).await? {
            result.push(view(&vm));
        }
    }
    for row in rows {
        if let Some((vm, _)) = current(hubs, &account().bind(row)?).await? {
            result.push(view(&vm));
        }
    }
    Ok(result)
}

pub(super) async fn launch(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    account: &Account,
    mut slot: NewHubVm,
    image: &BuildSnapshot,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "snapshot_ready";
    ready(hubs, image).await?;
    check_names(hubs, account, &slot, diagnostic).await?;
    diagnostic.stage = "generation";
    let generation = bootstrap::token()?;
    slot.labels.insert(GENERATION.into(), generation.clone());
    if let Some(plan) = &account.plan {
        diagnostic.stage = "plan_validation";
        plan.bind(&mut slot)?;
    }
    diagnostic.stage = "reservation";
    diagnostic.vm = Some(slot.name.clone());
    if !hubs
        .makings
        .reserve_member(
            tenant,
            &aura_db::VmSlot {
                ordinal: account.ordinal,
                machine: slot.name.clone(),
                generation,
                binding: Some((
                    slot.labels.get("aura.agent").ok_or(Error::Fleet)?.clone(),
                    slot.labels.get("aura.install").ok_or(Error::Fleet)?.clone(),
                )),
            },
        )
        .await?
    {
        diagnostic.stage = "reservation_occupied";
        return Err(Error::Fleet);
    }
    restore(hubs, &slot, image, account, tenant, diagnostic).await
}

async fn check_names(
    hubs: &CloudHubs,
    account: &Account,
    slot: &NewHubVm,
    diagnostic: &mut Diagnostic,
) -> Result<(), Error> {
    // Pre-migration native machines have no reservation. A historical
    // namesake must also fail before we consume any capacity.
    for name in [&account.name, &slot.name] {
        diagnostic.stage = "namesake_lookup";
        diagnostic.vm = Some(name.clone());
        if hubs
            .boxd
            .get(name)
            .await
            .map_err(|_| Error::Fleet)?
            .is_some()
        {
            diagnostic.stage = "namesake_exists";
            return Err(Error::Fleet);
        }
        if account.name == slot.name {
            break;
        }
    }
    Ok(())
}
