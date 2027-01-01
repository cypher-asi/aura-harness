//! The Grok plan's model list, from the CLI chat proxy.

use aura_core_auth::{CredentialResolver, ProviderKind};
use serde::Deserialize;

use super::{fetch_list, list_client, plan_credential, with_credential_headers};
use crate::model_catalog::{infer_tier, ModelBackend, ModelOption, GROK_PREFIX};
use crate::openai_responses::grok_api_base;
use crate::ReasonerError;

#[derive(Deserialize)]
struct ModelPage {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
}

/// Models the linked Grok plan can call, as `grok/<id>` selector entries.
///
/// # Errors
///
/// Fails when no Grok plan is linked, or the models list rejects or
/// cannot be reached.
pub async fn fetch_grok_models(
    resolver: &dyn CredentialResolver,
) -> Result<Vec<ModelOption>, ReasonerError> {
    fetch_grok_models_from(resolver, &grok_api_base()).await
}

pub(super) async fn fetch_grok_models_from(
    resolver: &dyn CredentialResolver,
    base_url: &str,
) -> Result<Vec<ModelOption>, ReasonerError> {
    let credential = plan_credential(resolver, ProviderKind::Grok).await?;
    let client = list_client()?;
    let base = base_url.trim_end_matches('/');
    let request = with_credential_headers(
        client
            .get(format!("{base}/models"))
            .bearer_auth(&credential.bearer),
        &credential,
    );
    let page: ModelPage = fetch_list(request, "Grok models list").await?;
    Ok(page
        .data
        .into_iter()
        .filter(|m| !m.id.trim().is_empty())
        .map(grok_option)
        .collect())
}

fn grok_option(model: ModelEntry) -> ModelOption {
    let id = format!("{GROK_PREFIX}{}", model.id);
    ModelOption {
        label: model
            .name
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| model.id.clone()),
        tier: infer_tier(&id),
        id,
        backend: ModelBackend::Grok,
        installed: true,
    }
}
