//! A grant is capacity, not a machine. Only a fresh explicit prepare may
//! bind one, after live GitHub checks and before the first provider write.
use super::{
    catalog, AppState, CloudBuildSource, CloudHubs, Error, GithubLink, NewHubVm, Request, Slots,
    LABEL_ROLE, ROLE_QUEUE_RUNNER, ROLLOUT,
};
use aura_db::{PgPool, RunnerSlot, Tenant, TenantTx};

pub(super) struct Reservation<'a> {
    database: &'a PgPool,
    account: Tenant,
    grant: RunnerSlot,
}

impl Reservation<'_> {
    pub(super) fn bound(&self) -> bool {
        self.grant.repository.is_some()
    }

    pub(super) async fn bind(&self, request: &Request) -> Result<(), Error> {
        if request.action != "prepare" {
            return Err(Error::Fleet);
        }
        let mut tx = TenantTx::begin(self.database, self.account).await?;
        let id = i64::try_from(request.repository_id).map_err(|_| Error::Fleet)?;
        if !self
            .grant
            .bind(&mut tx, id, &request.repository.to_ascii_lowercase())
            .await?
        {
            return Err(Error::Fleet);
        }
        tx.commit().await?;
        Ok(())
    }
}

async fn capacity(
    database: &PgPool,
    account: Tenant,
    link: &GithubLink,
    release: &CloudBuildSource,
) -> Result<Vec<RunnerSlot>, Error> {
    let github_id = i64::try_from(link.github_user_id).map_err(|_| Error::Fleet)?;
    let mut tx = TenantTx::begin(database, account).await?;
    let rows = aura_db::runner_slots(&mut tx, github_id, &release.sha256).await?;
    if rows.is_empty() {
        return Err(Error::Fleet);
    }
    Ok(rows)
}

fn add(
    slots: &mut Slots,
    grant: &RunnerSlot,
    id: i64,
    repository: &str,
    github_id: u64,
    release: &CloudBuildSource,
) -> Result<(), Error> {
    let hash = blake3::hash(format!("aura-repo:{repository}").as_bytes()).to_hex();
    let name = format!("aura-queue-{}-{}", &hash[..8], grant.nonce);
    let labels = [
        (LABEL_ROLE.into(), ROLE_QUEUE_RUNNER.into()),
        (ROLLOUT.into(), format!("{id}:{github_id}:{}", grant.target)),
        ("aura.snapshot".into(), grant.snapshot.clone()),
        ("aura.release".into(), release.sha256.clone()),
    ];
    if name == release.holder || slots.insert(name, labels.into()).is_some() {
        return Err(Error::Fleet);
    }
    Ok(())
}

pub(super) async fn candidate<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    identity: &str,
    account: Tenant,
    link: &GithubLink,
    request: &Request,
) -> Result<(NewHubVm, CloudBuildSource, Option<Reservation<'a>>), Error> {
    let database = state.runner_pool.as_ref().ok_or(Error::Fleet)?;
    let release = catalog::approved(hubs, identity).map_err(|_| Error::Fleet)?;
    let rows = capacity(database, account, link, &release).await?;
    let id = i64::try_from(request.repository_id).map_err(|_| Error::Fleet)?;
    let repo = request.repository.to_ascii_lowercase();
    let owner = repo.split_once('/').ok_or(Error::Fleet)?.0;
    let mut free = None;
    let mut bound = None;
    for row in rows.into_iter().filter(|row| row.target == request.target) {
        match &row.repository {
            Some((key, name)) if *key == id => {
                if *name != repo {
                    return Err(Error::Fleet);
                }
                bound = Some(row);
            }
            None if request.action == "prepare" && row.owner == owner && free.is_none() => {
                free = Some(row);
            }
            _ => {}
        }
    }
    let grant = bound.or(free).ok_or(Error::Fleet)?;
    let mut slots = Slots::new();
    add(&mut slots, &grant, id, &repo, link.github_user_id, &release)?;
    let slot = request.slot(&slots, &account.user_id.to_string(), link.github_user_id)?;
    Ok((
        slot,
        release,
        Some(Reservation {
            database,
            account,
            grant,
        }),
    ))
}

pub(in crate::routes::fleet) async fn inventory_slots(
    state: &AppState,
    hubs: &CloudHubs,
    caller: &crate::auth::Caller,
) -> Result<(Slots, CloudBuildSource), Error> {
    let database = state.runner_pool.as_ref().ok_or(Error::Fleet)?;
    let release = catalog::approved(hubs, caller.user.as_str()).map_err(|_| Error::Fleet)?;
    let account = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(Error::Fleet)?;
    let link = state.github_links.get(account).await?.ok_or(Error::Fleet)?;
    let rows = capacity(database, account, &link, &release).await?;
    let mut slots = Slots::new();
    for row in rows {
        if let Some((id, repo)) = &row.repository {
            add(&mut slots, &row, *id, repo, link.github_user_id, &release)?;
        }
    }
    Ok((slots, release))
}
