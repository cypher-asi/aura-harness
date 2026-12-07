use super::{mpsc, Arc, UiCommand, Workspace};

/// Start `AURA_DB_MODE`'s sync for the workspace's store; the store the
/// app reads records with in read and primary modes.
pub(super) fn open(
    workspace: &Workspace,
    account_owner: Option<&str>,
    host_owner: aura_core_auth::Owner,
    cmd_tx: &mpsc::Sender<UiCommand>,
) -> anyhow::Result<Option<Arc<dyn aura_store_db::ReadStore>>> {
    let owner = match (account_owner, host_owner) {
        (Some(id), aura_core_auth::Owner::Zos { user_id }) if id != user_id => {
            anyhow::bail!("Account host is signed into a different ZOS identity")
        }
        (Some(id), _) => aura_core_auth::Owner::Zos { user_id: id.into() },
        (None, owner) => owner,
    };

    let around = crate::db_shadow::Surroundings {
        data_dir: &workspace.data_dir,
        ui: cmd_tx,
    };
    Ok(crate::db_shadow::start(&workspace.store, &owner, &around))
}
