//! Dynamic fleet enrollment. A runner grant never entitles the caller to an
//! agent or vice versa. Only bootstrap can consume a fresh agent grant.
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
}

impl Reservation<'_> {
    pub(super) async fn commit(self, agent: &str, name: &str) -> Result<(), Error> {
        let mut tx = TenantTx::begin(self.db, self.account).await?;
        if !self.grant.bind(&mut tx, agent, name).await? {
            return Err(Error::Fleet);
        }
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

fn select(
    grants: Vec<AgentSlot>,
    request: &Request,
    owner: &str,
    release: &CloudBuildSource,
) -> Result<(Slots, Option<AgentSlot>), Error> {
    let mut slots = Slots::new();
    if request.action == Action::Bootstrap {
        let agent = request.agent.as_deref().ok_or(Error::Fleet)?;
        if request.owner.as_deref() != Some(owner)
            || agent.len() != 64
            || !agent
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            || request.name == release.holder
            || grants
                .iter()
                .any(|g| g.binding.as_ref().is_some_and(|(id, _)| id == agent))
        {
            return Err(Error::Fleet);
        }
        let grant = grants
            .into_iter()
            .find(|g| g.binding.is_none() && name(&g.install, agent) == request.name)
            .ok_or(Error::Fleet)?;
        slots.insert(
            request.name.clone(),
            labels(&grant.install, agent, owner, &release.sha256),
        );
        return Ok((slots, Some(grant)));
    }
    for grant in grants {
        if let Some((agent, machine)) = grant.binding {
            if machine != name(&grant.install, &agent) || machine == release.holder {
                return Err(Error::Fleet);
            }
            slots.insert(
                machine,
                labels(&grant.install, &agent, owner, &release.sha256),
            );
        }
    }
    Ok((slots, None))
}

pub(super) async fn enrollment<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    caller: &Caller,
    request: &Request,
) -> Result<(Slots, CloudBuildSource, Option<Reservation<'a>>), Error> {
    let subject = caller.user.as_str();
    if hubs.slots.is_some() {
        let (slots, release) = catalog::enrollment(hubs, subject)?;
        return Ok((slots, release, None));
    }
    if request.action == Action::Ensure {
        return Err(Error::Fleet);
    }
    from_grants(state, hubs, caller, request).await
}

async fn from_grants<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    caller: &Caller,
    request: &Request,
) -> Result<(Slots, CloudBuildSource, Option<Reservation<'a>>), Error> {
    let subject = caller.user.as_str();
    let db = state.runner_pool.as_ref().ok_or(Error::Fleet)?;
    let account = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(Error::Fleet)?;
    let link = if request.action == Action::List {
        state.github_links.get(account).await?
    } else {
        None
    };
    let release = catalog::for_pool(
        state,
        hubs,
        subject,
        account,
        link.as_ref().map(|l| l.github_user_id),
    )
    .await?;
    let grants = {
        let mut tx = TenantTx::begin(db, account).await?;
        aura_db::agent_slots(&mut tx, &release.sha256).await?
    };
    let enrolled = !grants.is_empty();
    let owner = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
    let (mut slots, grant) = select(grants, request, &owner[..8], &release)?;
    if request.action == Action::List {
        let runners = if let Some(link) = &link {
            managed::pool::append_inventory(db, account, link, &release, &mut slots).await?
        } else {
            false
        };
        if !enrolled && !runners {
            return Err(Error::Fleet);
        }
    }
    Ok((
        slots,
        release,
        grant.map(|grant| Reservation { db, account, grant }),
    ))
}
