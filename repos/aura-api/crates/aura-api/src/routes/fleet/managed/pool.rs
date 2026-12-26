//! A grant is capacity, not a machine. Only a fresh explicit prepare may
//! bind one, after live GitHub checks and before the first provider write.
use super::super::channel::{Catalog, Version};
use super::Reason;
use super::{
    catalog, AppState, CloudHubs, Error, GithubLink, NewHubVm, Request, Slots, LABEL_ROLE,
    ROLE_QUEUE_RUNNER, ROLLOUT,
};
use aura_db::{PgPool, RunnerSlot, Tenant, TenantTx};

pub(super) struct Reservation<'a> {
    database: &'a PgPool,
    account: Tenant,
    grant: RunnerSlot,
    catalog: Catalog,
}

impl Reservation<'_> {
    pub(super) fn bound(&self) -> bool {
        self.grant.repository.is_some()
    }

    pub(super) async fn bind(
        &self,
        request: &Request,
        machine: &str,
        version: &Version,
    ) -> Result<(), Error> {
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
        self.catalog.record(&mut tx, machine, version).await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn capacity(
    database: &PgPool,
    account: Tenant,
    link: &GithubLink,
    catalog: &Catalog,
) -> Result<Vec<RunnerSlot>, Error> {
    let github_id = i64::try_from(link.github_user_id)
        .map_err(|_| super::super::enrollment_refused("github_id_out_of_range"))?;
    let mut tx = TenantTx::begin(database, account).await?;
    Ok(aura_db::runner_slots(&mut tx, github_id, catalog.pin()).await?)
}

fn machine(repository: &str, grant: &RunnerSlot) -> String {
    let hash = blake3::hash(format!("aura-repo:{repository}").as_bytes()).to_hex();
    format!("aura-queue-{}-{}", &hash[..8], grant.nonce)
}

fn add(
    slots: &mut Slots,
    grant: &RunnerSlot,
    id: i64,
    name: String,
    github_id: u64,
    release: &Version,
) -> Result<(), Error> {
    let labels = [
        (LABEL_ROLE.into(), ROLE_QUEUE_RUNNER.into()),
        (ROLLOUT.into(), format!("{id}:{github_id}:{}", grant.target)),
        ("aura.snapshot".into(), grant.snapshot.clone()),
        ("aura.release".into(), release.sha256.clone()),
    ];
    if slots.insert(name, labels.into()).is_some() {
        return Err(super::super::enrollment_refused(
            "runner_inventory_duplicate",
        ));
    }
    Ok(())
}

fn pick(
    rows: Vec<RunnerSlot>,
    request: &Request,
    id: i64,
    repo: &str,
) -> Result<RunnerSlot, Error> {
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
    bound
        .or(free)
        .ok_or(Error::Managed(if request.action == "prepare" {
            Reason::Capacity
        } else {
            Reason::Binding
        }))
}

async fn automatic(
    state: &AppState,
    account: Tenant,
    github_id: u64,
    request: &Request,
    rows: Vec<aura_db::AutomaticRunner>,
    id: i64,
    repo: &str,
) -> Result<(RunnerSlot, Catalog), Error> {
    for row in rows {
        let slot = row.slot;
        if let Some((key, name)) = &slot.repository {
            if *key == id && slot.target == request.target {
                if !row.eligible || name != repo {
                    return Err(Error::Managed(Reason::Binding));
                }
                let image = catalog::automatic_image(state, Some(slot.pin())).await?;
                return Ok((slot, Catalog::Image(image)));
            }
        }
    }
    if request.action != "prepare" {
        return Err(Error::Managed(Reason::Binding));
    }
    let owner = repo.split_once('/').ok_or(Error::Fleet)?.0;
    let image = catalog::automatic_image(state, None).await?;
    // This is a name, not a credential. The unique insert and provider
    // occupancy check both fail closed on collision.
    let key = format!(
        "runner:{}:{}:{id}:{}",
        account.org_id, account.user_id, request.target
    );
    let nonce = blake3::hash(key.as_bytes()).to_hex()[..8].to_owned();
    let slot = RunnerSlot::automatic(
        account,
        i64::try_from(github_id).map_err(|_| Error::Fleet)?,
        nonce,
        owner.into(),
        request.target.clone(),
        image.sha256.clone(),
        image.snapshot.id.clone(),
    );
    Ok((slot, Catalog::Image(image)))
}

pub(super) async fn candidate<'a>(
    state: &'a AppState,
    hubs: &CloudHubs,
    account: Tenant,
    link: &GithubLink,
    request: &Request,
) -> Result<(NewHubVm, Version, Option<Reservation<'a>>), Error> {
    let database = state
        .runner_pool
        .as_ref()
        .ok_or(Error::Managed(Reason::PoolMissing))?;
    let repo = request.repository.to_ascii_lowercase();
    let (grant, catalog) = select_slot(state, database, account, link, request, &repo).await?;
    let id = i64::try_from(request.repository_id).map_err(|_| Error::Managed(Reason::Request))?;
    let name = machine(&repo, &grant);
    catalog.check_slot(&name, &grant.snapshot)?;
    let release = if grant.repository.is_some() {
        catalog
            .installed(&name)
            .map_err(|e| Reason::Release.classify(e))?
    } else {
        catalog
            .latest(hubs)
            .await
            .map_err(|e| Reason::Release.classify(e))?
    };
    let mut slots = Slots::new();
    add(&mut slots, &grant, id, name, link.github_user_id, &release)?;
    let slot = request.slot(&slots, &account.user_id.to_string(), link.github_user_id)?;
    Ok((
        slot,
        release,
        Some(Reservation {
            database,
            account,
            grant,
            catalog,
        }),
    ))
}

pub(in crate::routes::fleet) async fn append_inventory(
    state: &AppState,
    database: &PgPool,
    account: Tenant,
    link: &GithubLink,
    policy: catalog::Policy,
    slots: &mut Slots,
) -> Result<(), Error> {
    match policy {
        catalog::Policy::Explicit(catalog) => {
            for row in capacity(database, account, link, &catalog).await? {
                append(slots, &row, &catalog, link.github_user_id)?;
            }
        }
        catalog::Policy::Automatic(rows) => {
            for row in rows.into_iter().filter(|row| row.eligible) {
                // An unavailable image cannot hide the caller's other roles.
                if let Ok(image) = catalog::automatic_image(state, Some(row.slot.pin())).await {
                    append(
                        slots,
                        &row.slot,
                        &Catalog::Image(image),
                        link.github_user_id,
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn append(
    slots: &mut Slots,
    row: &RunnerSlot,
    catalog: &Catalog,
    github_id: u64,
) -> Result<(), Error> {
    if let Some((id, repo)) = &row.repository {
        let name = machine(repo, row);
        catalog.check_slot(&name, &row.snapshot)?;
        let release = catalog.installed(&name)?;
        add(slots, row, *id, name, github_id, &release)?;
    }
    Ok(())
}

async fn select_slot(
    state: &AppState,
    database: &PgPool,
    account: Tenant,
    link: &GithubLink,
    request: &Request,
    repo: &str,
) -> Result<(RunnerSlot, Catalog), Error> {
    let policy = catalog::for_pool(state, database, account, link.github_user_id)
        .await
        .map_err(|e| Reason::Enrollment.classify(e))?;
    let id = i64::try_from(request.repository_id).map_err(|_| Error::Managed(Reason::Request))?;
    match policy {
        catalog::Policy::Explicit(catalog) => {
            let rows = capacity(database, account, link, &catalog)
                .await
                .map_err(|e| Reason::Enrollment.classify(e))?;
            Ok((pick(rows, request, id, repo)?, catalog))
        }
        catalog::Policy::Automatic(rows) => {
            automatic(state, account, link.github_user_id, request, rows, id, repo).await
        }
    }
}
