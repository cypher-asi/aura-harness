//! Webhook secrets: only a hash of each is kept, under its hook.

use super::keys;
use super::store::WorkflowStore;
use super::WorkflowStoreError;
use crate::cf;
use aura_core_workflows::WorkflowId;
use rocksdb::WriteBatch;
use serde::{Deserialize, Serialize};

/// A webhook ignition's secret, as stored: a blake3 hash of it, never
/// the secret itself, and the workflow it starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookRecord {
    pub workflow_id: WorkflowId,
    /// blake3 of the secret, hex
    pub secret_hash: String,
}

impl WorkflowStore {
    /// The record of webhook `hook_id`, if it has a secret.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn hook(&self, hook_id: &str) -> Result<Option<WebhookRecord>, WorkflowStoreError> {
        self.read(cf::WORKFLOWS, &keys::hook(hook_id), "a webhook")
    }

    /// Give webhook `hook_id` of `workflow_id` the secret hashed to
    /// `secret_hash`, replacing any before it.
    ///
    /// # Errors
    /// Sealing, encoding and store failures.
    pub fn set_hook(
        &self,
        hook_id: &str,
        workflow_id: &WorkflowId,
        secret_hash: String,
    ) -> Result<(), WorkflowStoreError> {
        let record = WebhookRecord {
            workflow_id: workflow_id.clone(),
            secret_hash,
        };
        let mut batch = WriteBatch::default();
        let value = self.encode(&record, "a webhook")?;
        batch.put_cf(&self.cf(cf::WORKFLOWS)?, keys::hook(hook_id), value);
        self.commit(batch, "a webhook")
    }
}
