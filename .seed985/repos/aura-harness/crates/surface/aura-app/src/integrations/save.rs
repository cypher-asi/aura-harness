//! A Save from an integration's page: each setting changed, in order,
//! then the key or login typed. It stops at the first refusal, so what
//! came before it is kept and nothing after it is tried.

use super::Integrations;
use aura_engine_integrations::{IntegrationError, Secret};
use aura_ui::events::{IntegrationChanges, IntegrationCredentials};

/// What a Save that worked says: `saved`, then what signing in said.
const SAVED: &str = "saved";

impl Integrations {
    /// Apply `changes` to integration `id`: what it said, or the first
    /// error.
    pub(crate) async fn save(
        &self,
        id: &str,
        changes: IntegrationChanges,
    ) -> Result<String, IntegrationError> {
        let registry = &self.registry;
        for field in &changes.config {
            registry.configure(id, &field.key, &field.value).await?;
        }
        let connected = match changes.credentials {
            None => return Ok(SAVED.to_string()),
            Some(IntegrationCredentials::Key { secret }) => {
                registry.connect(id, Secret::new(secret)).await?
            }
            Some(IntegrationCredentials::Login { username, password }) => {
                registry.connect_login(id, &username, &password).await?
            }
        };
        Ok(format!("{SAVED}; connected: {}", connected.summary))
    }
}
