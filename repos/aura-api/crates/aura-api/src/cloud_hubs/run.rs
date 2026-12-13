//! The driver: one request's share of making a hub ([`CloudHubs::make`]),
//! reading where it stands ([`CloudHubs::status`]), and ending it
//! ([`CloudHubs::destroy`]), with the clean-up a failed attempt needs.

use super::making::{key_name, machine_name, BuildNamed, MakeState, Making, Step, MAX_RETRIES};
use super::steps::{Flow, StepError};
use super::{CloudBuildSource, CloudHubs, MakeError, Owner, LEASE_MS};
use crate::hubs::{HubKind, HubRecord, HubState};
use aura_db::{DbError, Tenant};
use std::time::Instant;

impl CloudHubs {
    /// Make the caller's hub run `build` (the cloud build their machines
    /// run), or carry on making it, for up to [`Self::budget`]; where it
    /// stands then. A made hub on another build is refreshed onto it, and
    /// an asleep one is woken.
    ///
    /// # Errors
    /// [`MakeError::TooMany`] when a new attempt would pass the day's
    /// limit; [`MakeError::BuildRefused`], [`MakeError::OrgShared`] or
    /// [`MakeError::Boxd`] from [`Self::admit`], before anything is made
    /// or counted; [`MakeError::Db`].
    pub async fn make(
        &self,
        owner: &Owner<'_>,
        build: &CloudBuildSource,
    ) -> Result<Making, MakeError> {
        let named = BuildNamed::of(build);
        let now = self.now();
        let current = self.makings.get(owner.tenant).await?;
        let hub = owner.hubs.get(owner.tenant).await?;
        if let Some(ready) = running_elsewhere(hub.as_ref(), current.as_ref(), now) {
            return Ok(ready);
        }
        let mut making = match current {
            Some(m) if m.state == MakeState::Making && m.is_leased(now) => return Ok(m),
            Some(mut m) if m.state == MakeState::Making => {
                self.follow_build(owner, &mut m, &named, build).await?;
                m
            }
            Some(mut m)
                if m.state == MakeState::Ready && names_machine(hub.as_ref(), &m.machine) =>
            {
                let Some(step) = m.refresh_from(&named.sha256, now) else {
                    return Ok(m);
                };
                self.admit(owner, build).await?;
                tracing::info!(machine = %m.machine, step = step.as_str(), "refreshing a cloud hub");
                m.begin_refresh(step, &named, now);
                m
            }
            Some(m) if m.state == MakeState::Failed && m.cleanup_pending => {
                return self.clean_up_failed(owner, m).await;
            }
            earlier => {
                if earlier.as_ref().is_some_and(|m| !m.may_start(now)) {
                    return Err(MakeError::TooMany);
                }
                self.admit(owner, build).await?;
                let machine = machine_name(owner.tenant.user_id);
                let mut making = Making::start(machine, earlier.as_ref(), now);
                making.take_build(&named);
                making
            }
        };
        making.lease_until_ms = now + LEASE_MS;
        self.makings.put(owner.tenant, &making).await?;
        self.run_steps(owner, &mut making, build).await?;
        making.lease_until_ms = 0;
        making.updated_at_ms = self.now();
        self.makings.put(owner.tenant, &making).await?;
        Ok(making)
    }

    /// An attempt under way installs the caller's build when it hasn't
    /// started installing one yet and the caller now names another.
    async fn follow_build(
        &self,
        owner: &Owner<'_>,
        making: &mut Making,
        named: &BuildNamed,
        build: &CloudBuildSource,
    ) -> Result<(), MakeError> {
        let early = matches!(making.step, Step::Machine | Step::Running | Step::Build);
        let changed = making.sha256.as_deref() != Some(named.sha256.as_str())
            || making.holder.as_deref() != Some(named.holder.as_str());
        if early && changed {
            self.admit(owner, build).await?;
            making.take_build(named);
        }
        Ok(())
    }

    /// Where making the caller's hub stands, without running a step.
    ///
    /// # Errors
    /// [`DbError`].
    pub async fn status(&self, tenant: Tenant) -> Result<Option<Making>, DbError> {
        self.makings.get(tenant).await
    }

    /// Destroy the caller's cloud hub: its machine, its keys, its grant
    /// and its `hubs` row. One that is still being made stops first.
    ///
    /// # Errors
    /// [`MakeError::Cleanup`] naming what is left; [`MakeError::Db`].
    pub async fn destroy(&self, owner: &Owner<'_>) -> Result<(), MakeError> {
        let now = self.now();
        let machine = machine_name(owner.tenant.user_id);
        let mut making = self
            .makings
            .get(owner.tenant)
            .await?
            .unwrap_or_else(|| Making::start(machine, None, now));
        making.starts_ms.retain(|at| *at != now);
        making.state = MakeState::Failed;
        making.reason = Some("You destroyed this cloud hub.".to_string());
        making.lease_until_ms = 0;
        self.makings.put(owner.tenant, &making).await?;
        let cleaned = self.clean_up(owner, &mut making).await;
        making.cleanup_pending = cleaned.is_err();
        making.updated_at_ms = self.now();
        self.makings.put(owner.tenant, &making).await?;
        cleaned.map_err(MakeError::Cleanup)
    }

    async fn run_steps(
        &self,
        owner: &Owner<'_>,
        making: &mut Making,
        build: &CloudBuildSource,
    ) -> Result<(), MakeError> {
        let started = Instant::now();
        while making.state == MakeState::Making && started.elapsed() < self.budget {
            if making.is_overdue(self.now()) {
                self.fail(
                    owner,
                    making,
                    "making the hub took over 20 minutes".to_string(),
                )
                .await;
                break;
            }
            if let Some(stopped) = self.stopped_meanwhile(owner.tenant).await? {
                *making = stopped;
                break;
            }
            let go_on = self.one_step(owner, making, build).await;
            making.updated_at_ms = self.now();
            self.makings.put(owner.tenant, making).await?;
            if !go_on {
                break;
            }
        }
        Ok(())
    }

    /// Run the current step and record what it came to; whether to run
    /// the next one in this request.
    async fn one_step(
        &self,
        owner: &Owner<'_>,
        making: &mut Making,
        build: &CloudBuildSource,
    ) -> bool {
        let step = making.step;
        match self.step(making, owner, build).await {
            Ok(Flow::Next) => {
                making.step = step.next();
                making.retries = 0;
                making.reason = None;
                if making.step == Step::Done {
                    making.state = MakeState::Ready;
                    making.refreshing = false;
                }
                tracing::info!(step = step.as_str(), machine = %making.machine, "cloud hub step done");
                true
            }
            Ok(Flow::Wait) => false,
            Ok(Flow::Back(to)) => {
                making.step = to;
                true
            }
            Err(StepError::Transient(why)) => {
                making.retries += 1;
                if making.retries > MAX_RETRIES {
                    self.fail(owner, making, why).await;
                } else {
                    making.reason = Some(why);
                }
                false
            }
            Err(StepError::Fatal(why)) => {
                self.fail(owner, making, why).await;
                false
            }
        }
    }

    /// The attempt as kept, when a `DELETE` ended it while this request
    /// ran.
    async fn stopped_meanwhile(&self, tenant: Tenant) -> Result<Option<Making>, DbError> {
        let kept = self.makings.get(tenant).await?;
        Ok(kept.filter(|m| m.state == MakeState::Failed))
    }

    async fn fail(&self, owner: &Owner<'_>, making: &mut Making, why: String) {
        tracing::warn!(step = making.step.as_str(), machine = %making.machine, %why, "cloud hub failed");
        if making.refreshing {
            // A hub that ran before the refresh keeps running as it was.
            making.state = MakeState::Ready;
            making.step = Step::Done;
            making.refreshing = false;
            making.after_wake = None;
            making.reason = Some(if making.asleep {
                format!("waking the hub stopped; it stays asleep: {why}")
            } else {
                format!("refreshing the hub stopped; it runs as before: {why}")
            });
            return;
        }
        making.state = MakeState::Failed;
        match self.clean_up(owner, making).await {
            Ok(()) => making.reason = Some(why),
            Err(left) => {
                making.cleanup_pending = true;
                making.reason = Some(format!("{why} (clean-up unfinished: {left})"));
            }
        }
    }

    async fn clean_up_failed(
        &self,
        owner: &Owner<'_>,
        mut making: Making,
    ) -> Result<Making, MakeError> {
        if let Ok(()) = self.clean_up(owner, &mut making).await {
            making.cleanup_pending = false;
        }
        making.updated_at_ms = self.now();
        self.makings.put(owner.tenant, &making).await?;
        Ok(making)
    }

    /// Undo what an attempt made: the machine, every key of its name, its
    /// grant and its `hubs` row. Each part is tried; what fails is said.
    async fn clean_up(&self, owner: &Owner<'_>, making: &mut Making) -> Result<(), String> {
        let mut left = Vec::new();
        if let Err(error) = self.boxd.destroy(&making.machine).await {
            left.push(format!("the machine {}: {error}", making.machine));
        }
        match self.boxd.keys_named(&key_name(&making.machine)).await {
            Ok(keys) => {
                for key in keys {
                    if let Err(error) = self.boxd.delete_key(&key.id).await {
                        left.push(format!("a hub key: {error}"));
                    }
                }
            }
            Err(error) => left.push(format!("the hub's keys: {error}")),
        }
        if let Err(error) = self.retire(owner, making).await {
            left.push(format!("the hub's row and grant: {error}"));
        }
        if left.is_empty() {
            Ok(())
        } else {
            Err(left.join("; "))
        }
    }

    /// Revoke the attempt's grant and retire the `hubs` row naming its
    /// machine.
    async fn retire(&self, owner: &Owner<'_>, making: &Making) -> Result<(), DbError> {
        let now = self.now();
        if let Some(hub_id) = making.hub_id {
            if let Some(mut grant) = owner.grants.get(owner.tenant, hub_id).await? {
                if grant.revoked_at_ms.is_none() {
                    grant.revoked_at_ms = Some(now);
                    owner.grants.put(owner.tenant, &grant).await?;
                }
            }
            owner.hub_auth.forget(hub_id);
        }
        if let Some(mut row) = owner.hubs.get(owner.tenant).await? {
            if names_machine(Some(&row), &making.machine) {
                row.registration.state = HubState::Retired;
                row.last_seen_at_ms = now;
                owner.hubs.put(owner.tenant, &row).await?;
            }
        }
        Ok(())
    }
}

/// A live cloud hub on a machine this attempt doesn't make (one made by
/// `aura cloud activate` before hubs moved to Aura's account) is the
/// user's hub: nothing is made.
fn running_elsewhere(
    hub: Option<&HubRecord>,
    current: Option<&Making>,
    now: i64,
) -> Option<Making> {
    let hub = hub?;
    let live_cloud = hub.registration.kind == HubKind::Cloud && crate::hubs::is_live(hub, now);
    let machine = hub.registration.machine.clone()?;
    if !live_cloud || current.is_some_and(|m| m.machine == machine) {
        return None;
    }
    let mut ready = Making::start(machine, None, now);
    ready.starts_ms.clear();
    ready.state = MakeState::Ready;
    ready.step = Step::Done;
    ready.hub_id = Some(hub.hub_id);
    Some(ready)
}

/// Whether `hub` is a cloud hub row, not retired, naming `machine`.
fn names_machine(hub: Option<&HubRecord>, machine: &str) -> bool {
    hub.is_some_and(|hub| {
        hub.registration.kind == HubKind::Cloud
            && hub.registration.state != HubState::Retired
            && hub.registration.machine.as_deref() == Some(machine)
    })
}
