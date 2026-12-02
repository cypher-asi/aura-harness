//! Connect: a credential is checked with the integration's health check
//! and stored only once it passes. A key or token goes through
//! [`Registry::connect`], a username and password through
//! [`Registry::connect_login`].

use super::{blocking, how_to_sign_in, Registry};
use crate::context::SecretSource;
use crate::error::IntegrationError;
use crate::integration::{HealthReport, Integration};
use crate::secret::Secret;
use std::sync::Arc;

impl Registry {
    /// Connect `id` with `secret`: check its health with it, and only
    /// then store it, sealed.
    ///
    /// # Errors
    /// `id` takes no key or token, `secret` is empty, the health check
    /// failed, or the store can't be written. Nothing is stored then.
    pub async fn connect(
        &self,
        id: &str,
        secret: Secret,
    ) -> Result<HealthReport, IntegrationError> {
        let integration = self.find(id)?;
        let manifest = integration.manifest();
        let Some(key) = manifest.auth.key() else {
            let why = format!(
                "{} takes no key: {}",
                manifest.name,
                how_to_sign_in(manifest)
            );
            return Err(refused(integration.as_ref(), why));
        };
        if secret.is_empty() {
            let empty = format!("the {} is empty", key.label.to_lowercase());
            return Err(refused(integration.as_ref(), empty));
        }
        self.check_and_store(integration.as_ref(), secret).await
    }

    /// Connect `id`, which signs in with a username and password
    /// ([`crate::AuthKind::Login`]): check its health with them, and
    /// only then store them as one credential.
    ///
    /// # Errors
    /// `id` doesn't sign in that way, either is empty, the health check
    /// failed, or the store can't be written (only the vault keeps a
    /// login). Nothing is stored then.
    pub async fn connect_login(
        &self,
        id: &str,
        username: &str,
        password: &str,
    ) -> Result<HealthReport, IntegrationError> {
        let integration = self.find(id)?;
        let manifest = integration.manifest();
        let Some(login) = manifest.auth.login() else {
            let other = format!("{} takes no username and password", manifest.name);
            return Err(refused(integration.as_ref(), other));
        };
        let secret = Secret::login(username, password);
        if secret.is_empty() {
            let empty = format!(
                "the {} and the {} are both needed",
                login.username_label.to_lowercase(),
                login.password_label.to_lowercase()
            );
            return Err(refused(integration.as_ref(), empty));
        }
        self.check_and_store(integration.as_ref(), secret).await
    }

    async fn check_and_store(
        &self,
        integration: &dyn Integration,
        secret: Secret,
    ) -> Result<HealthReport, IntegrationError> {
        let manifest = integration.manifest();
        let ctx = self
            .context(manifest.id.as_str())
            .await?
            .with_secret(secret.clone(), SecretSource::Candidate);
        let report = ctx.timed(integration.health(&ctx)).await?;
        let (secrets, id) = (Arc::clone(&self.secrets), manifest.id.clone());
        blocking(move || secrets.put(&id, &secret)).await?;
        tracing::info!(integration = %manifest.id, "Integration connected");
        Ok(report)
    }
}

/// Connect refused for `integration`, saying `why`.
fn refused(integration: &dyn Integration, why: String) -> IntegrationError {
    let manifest = integration.manifest();
    IntegrationError::BadConfig {
        id: manifest.id.clone(),
        key: "connect".to_string(),
        message: why,
    }
}
