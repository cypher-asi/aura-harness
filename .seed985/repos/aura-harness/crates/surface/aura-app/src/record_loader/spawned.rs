//! What started an agent, as its row shows it.
/// `spawned_by` as an agent's row shows it.
pub(super) fn view(spawned_by: &aura_store_db::SpawnedBy) -> aura_ui::events::SpawnedByView {
    match spawned_by {
        aura_store_db::SpawnedBy::Workflow {
            workflow_id,
            run_id,
            node_id,
        } => aura_ui::events::SpawnedByView::Workflow {
            workflow_id: workflow_id.to_string(),
            run_id: run_id.to_string(),
            node_id: node_id.to_string(),
        },
    }
}
