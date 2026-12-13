//! The ChatGPT plan's model list, as Codex shows it in its model picker.

use aura_core_auth::{codex_client_version, CredentialResolver, ProviderKind};
use serde::Deserialize;

use super::{fetch_list, list_client, plan_credential, with_credential_headers};
use crate::model_catalog::{infer_tier, LiveModelInfo, ModelBackend, ModelOption, CHATGPT_PREFIX};
use crate::openai_responses::chatgpt_api_base;
use crate::ReasonerError;

#[derive(Deserialize)]
struct CodexModels {
    #[serde(default)]
    models: Vec<CodexModel>,
}

#[derive(Deserialize)]
struct CodexModel {
    slug: String,
    #[serde(default)]
    display_name: Option<String>,
    /// `"list"` for the models Codex offers in its picker; `"hide"` and
    /// `"none"` for the rest.
    #[serde(default)]
    visibility: Option<String>,
    /// Picker order, lowest first.
    #[serde(default)]
    priority: Option<i64>,
    /// Window Codex uses by default.
    #[serde(default)]
    context_window: Option<i64>,
    /// Largest window the model accepts, when Codex must opt into it.
    #[serde(default)]
    max_context_window: Option<i64>,
}

impl CodexModel {
    fn is_listed(&self) -> bool {
        !self.slug.trim().is_empty() && self.visibility.as_deref().is_none_or(|v| v == "list")
    }
}

/// Models the linked ChatGPT plan offers in Codex's model picker, in
/// Codex's order, as `chatgpt/<slug>` selector entries with the context
/// window Codex uses for each.
///
/// # Errors
///
/// Fails when no ChatGPT plan is linked, or the models list rejects or
/// cannot be reached.
pub async fn fetch_chatgpt_models(
    resolver: &dyn CredentialResolver,
) -> Result<Vec<(ModelOption, LiveModelInfo)>, ReasonerError> {
    fetch_chatgpt_models_from(resolver, &chatgpt_api_base()).await
}

pub(super) async fn fetch_chatgpt_models_from(
    resolver: &dyn CredentialResolver,
    base_url: &str,
) -> Result<Vec<(ModelOption, LiveModelInfo)>, ReasonerError> {
    let credential = plan_credential(resolver, ProviderKind::Chatgpt).await?;
    let client = list_client()?;
    let base = base_url.trim_end_matches('/');

    let request = client
        .get(format!("{base}/models"))
        .query(&[("client_version", codex_client_version())])
        .bearer_auth(&credential.bearer);
    let request = with_credential_headers(request, &credential);
    let list: CodexModels = fetch_list(request, "ChatGPT models list").await?;
    let mut models: Vec<CodexModel> = list
        .models
        .into_iter()
        .filter(CodexModel::is_listed)
        .collect();
    models.sort_by_key(|m| m.priority.unwrap_or(i64::MAX));
    Ok(models.into_iter().map(chatgpt_entry).collect())
}

fn chatgpt_entry(model: CodexModel) -> (ModelOption, LiveModelInfo) {
    let id = format!("{CHATGPT_PREFIX}{}", model.slug);
    let info = LiveModelInfo {
        context_window: model
            .context_window
            .or(model.max_context_window)
            .and_then(|tokens| u64::try_from(tokens).ok()),
        max_output: None,
        price: None,
    };
    let option = ModelOption {
        label: model
            .display_name
            .filter(|n| !n.is_empty())
            .unwrap_or(model.slug),
        tier: infer_tier(&id),
        id,
        backend: ModelBackend::Chatgpt,
        installed: true,
    };
    (option, info)
}
