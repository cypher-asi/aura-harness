//! What the Integrations panel shows of each integration: one [`Check`]
//! (status and whether a credential is stored, under one time limit),
//! and its settings and access, which are in memory.

use super::{blocking, IntegrationView, Registry};
use crate::integration::Status;
use crate::manifest::{ConfigField, Manifest};
use std::sync::Arc;

/// What one check of an integration found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// Whether it is ready; a check that failed or ran past the time
    /// limit is [`Status::Misconfigured`], saying why
    pub status: Status,
    /// Whether a credential is stored for it
    pub stored: bool,
}

impl Registry {
    /// Check `id`: its status and whether a credential is stored, read
    /// at once and within the time limit together, so neither a slow
    /// status nor a hung store holds the answer up past it. Never fails:
    /// what went wrong is the status.
    pub async fn check(&self, id: &str) -> Check {
        let manifest_id = match self.find(id) {
            Ok(integration) => integration.manifest().id.clone(),
            Err(error) => return misconfigured(error.to_string()),
        };
        let secrets = Arc::clone(&self.secrets);
        let stored = async move {
            blocking(move || secrets.has(&manifest_id))
                .await
                .unwrap_or(false)
        };
        let both = async { tokio::join!(self.status(id), stored) };
        match tokio::time::timeout(self.timeout, both).await {
            Ok((Ok(status), stored)) => Check { status, stored },
            Ok((Err(error), stored)) => Check {
                stored,
                ..misconfigured(error.to_string())
            },
            Err(_) => misconfigured(format!("its check took longer than {:?}", self.timeout)),
        }
    }

    /// `manifest`'s settings, each with its value or default: read from
    /// memory, no IO.
    #[must_use]
    pub fn config_values(&self, manifest: &Manifest) -> Vec<(ConfigField, Option<String>)> {
        let config = self.config_of(manifest);
        manifest
            .config
            .iter()
            .map(|field| (field.clone(), config.get(&field.key).cloned()))
            .collect()
    }

    /// Every integration as the panel shows it, in order, each checked
    /// in turn.
    pub async fn views(&self) -> Vec<IntegrationView> {
        let mut views = Vec::with_capacity(self.integrations.len());
        for integration in &self.integrations {
            views.push(self.view(integration.manifest()).await);
        }
        views
    }

    async fn view(&self, manifest: &Manifest) -> IntegrationView {
        let Check { status, stored } = self.check(manifest.id.as_str()).await;
        IntegrationView {
            config: self.config_values(manifest),
            access: self.access(&manifest.id),
            stored,
            status,
            manifest: manifest.clone(),
        }
    }
}

/// A check that could not tell, saying `why`.
fn misconfigured(why: String) -> Check {
    Check {
        status: Status::Misconfigured { why },
        stored: false,
    }
}
