//! Dynamic fleet enrollment. A runner grant never entitles the caller to an
//! agent or vice versa. Only bootstrap can consume a fresh agent grant.
use super::channel::Catalog;
use super::denial::Denial;
use super::{
    catalog, managed, Action, AppState, Caller, CloudHubs, Error, Labels, Request, Slots,
    LABEL_ROLE,
};
use crate::cloud_hubs::CloudBuildSource;
use aura_db::{AgentSlot, PgPool, Tenant, TenantTx};

pub(super) struct Reservation<'a> {
    db: &'a PgPool,
    account: Tenant,
    grant: AgentSlot,
    catalog: Catalog,
}

impl Reservation<'_> {
    pub(super) async fn commit(
        self,
        agent: &str,
        name: &str,
        source: &CloudBuildSource,
    ) -> Result<(), Error> {
        let mut tx = TenantTx::begin(self.db, self.account).await?;
        if !self.grant.bind(&mut tx, agent, name).await? {
            return Err(Error::Fleet);
        }
        self.catalog.record(&mut tx, name, source).await?;
        tx.commit().await?;
        Ok(())
    }
}

fn name(install: &str, agent: &str) -> String {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    format!("aura-agent-{install}-{}", &hash[..32])
}

fn labels(install: &str, agent: &str, owner: &str, release: &str) -> Labels {
    [
        (LABEL_ROLE.into(), "agent".into()),
        ("aura.owner".into(), owner.into()),
        ("aura.install".into(), install.into()),
        ("aura.agent".into(), agent.into()),
        ("aura.release".into(), release.into()),
    ]
    .into()
}

fn bootstrap_grant(
    grants: Vec<AgentSlot>,
    request: &Request,
    owner: &str,
    catalog: &Catalog,
) -> Result<AgentSlot, Error> {
    let agent = request
        .agent
        .as_deref()
        .ok_or_else(|| Denial::AgentMissing.refuse())?;
    if request.owner.as_deref() != Some(owner) {
        return Err(Denial::OwnerMismatch.refuse());
    }
    if agent.len() != 64
        || !agent
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Denial::InvalidAgent.refuse());
    }
    if request.name == catalog.holder() {
        return Err(Denial::HolderCollision.refuse());
    }
    if grants
        .iter()
        .any(|g| g.binding.as_ref().is_some_and(|(id, _)| id == agent))
    {
        return Err(Denial::AlreadyBound.refuse());
    }
    grants
        .into_iter()
        .find(|g| g.binding.is_none() && name(&g.install, agent) == request.name)
        .ok_or_else(|| Denial::NoMatchingFreeGrant.refuse())
}

fn select(
    grants: Vec<AgentSlot>,
    request: &Request,
    owner: &str,
    catalog: &Catalog,
) -> Result<(Slots, Option<AgentSlot>), Error> {
    let mut slots = Slots::new();
    if request.action == Action::Bootstrap {
        let grant = bootstrap_grant(grants, request, owner, catalog)?;
        return Ok((slots, Some(grant)));
    }
    for grant in grants {
        if let Some((agent, machine)) = grant.binding {
            if machine != name(&grant.install, &agent) {
                return Err(Denial::InvalidAgentBinding.refuse());
            }
            if machine == catalog.holder() {
                return Err(Denial::HolderCollision.refuse());
            }
            let release = catalog.installed(&machine)?;
            slots.insert(
                machine,
                labels(&grant.install, &agent, owner, &release.sha256),
            );
        }
    }
    Ok((slots, None))
}

type Enrollment<'a> = (Slots, Option<CloudBuildSource>, Option<Reservation<'a>>);

pub(super) async fn enrollment<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    caller: &Caller,
    request: &Request,
) -> Result<Enrollment<'a>, Error> {
    let subject = caller.user.as_str();
    if hubs.slots.is_some() {
        let (slots, release) = catalog::enrollment(hubs, subject)?;
        return Ok((slots, Some(release), None));
    }
    if request.action == Action::Ensure {
        return Err(Denial::EnsureUnsupported.refuse());
    }
    from_grants(state, hubs, caller, request).await
}

async fn enrollment_account<'a>(
    state: &'a AppState,
    caller: &Caller,
) -> Result<(&'a PgPool, Tenant), Error> {
    let db = state
        .runner_pool
        .as_ref()
        .ok_or_else(|| Denial::PoolMissing.refuse())?;
    let account = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or_else(|| Denial::AccountMissing.refuse())?;
    Ok((db, account))
}

async fn from_grants<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    caller: &Caller,
    request: &Request,
) -> Result<Enrollment<'a>, Error> {
    let subject = caller.user.as_str();
    let (db, account) = enrollment_account(state, caller).await?;
    let link = if request.action == Action::List {
        state.github_links.get(account).await?
    } else {
        None
    };
    let policy = catalog::for_pool(
        state,
        hubs,
        subject,
        account,
        link.as_ref().map(|l| l.github_user_id),
    )
    .await?;
    let grants = {
        let mut tx = TenantTx::begin(db, account).await?;
        aura_db::agent_slots(&mut tx, policy.pin()).await?
    };
    let enrolled = !grants.is_empty();
    let owner = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
    let (mut slots, grant) = select(grants, request, &owner[..8], &policy)?;
    if let Some(grant) = grant {
        let reservation = Reservation {
            db,
            account,
            grant,
            catalog: policy,
        };
        return fresh(hubs, request, &owner[..8], reservation).await;
    }
    if request.action == Action::List {
        let runners = if let Some(link) = &link {
            managed::pool::append_inventory(db, account, link, &policy, &mut slots).await?
        } else {
            false
        };
        if !enrolled && !runners {
            return Err(Denial::NoGrantsForPin.refuse());
        }
    }
    Ok((slots, None, None))
}

async fn fresh<'a>(
    hubs: &CloudHubs,
    request: &Request,
    owner: &str,
    reservation: Reservation<'a>,
) -> Result<Enrollment<'a>, Error> {
    let release = reservation.catalog.latest(hubs).await?;
    let agent = request
        .agent
        .as_deref()
        .ok_or_else(|| Denial::AgentMissing.refuse())?;
    let labels = labels(&reservation.grant.install, agent, owner, &release.sha256);
    let slots = Slots::from([(request.name.clone(), labels)]);
    Ok((slots, Some(release), Some(reservation)))
}
