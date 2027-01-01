//! Live model lists for linked plans, so the selector shows what the
//! plan can actually use instead of a list baked into the binary.

mod chatgpt;
mod grok;
#[cfg(test)]
mod tests;

use std::time::Duration;

use aura_core_auth::{CredentialResolver, InferenceCredential, ProviderKind};
use aura_core_types::ErrorChain;
use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::anthropic::anthropic_api_base;
use crate::model_catalog::{
    infer_tier, LiveModelInfo, LivePrice, ModelBackend, ModelOption, CLAUDE_PREFIX,
    OPENROUTER_PREFIX,
};
use crate::ReasonerError;

pub use chatgpt::fetch_chatgpt_models;
pub use grok::fetch_grok_models;

const LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// Guards against a server that keeps reporting `has_more`.
const MAX_PAGES: usize = 10;

#[derive(Deserialize)]
struct ModelPage {
    #[serde(default)]
    data: Vec<ModelEntry>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    last_id: Option<String>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
}

/// Models the linked Claude plan can call, newest first, as `claude/<id>`
/// selector entries.
///
/// # Errors
///
/// Fails when no Claude plan is linked, or the Models API rejects or
/// cannot be reached.
pub async fn fetch_claude_models(
    resolver: &dyn CredentialResolver,
) -> Result<Vec<ModelOption>, ReasonerError> {
    fetch_claude_models_from(resolver, &anthropic_api_base()).await
}

async fn fetch_claude_models_from(
    resolver: &dyn CredentialResolver,
    base_url: &str,
) -> Result<Vec<ModelOption>, ReasonerError> {
    let credential = plan_credential(resolver, ProviderKind::Claude).await?;
    let client = list_client()?;
    let base = base_url.trim_end_matches('/');

    let mut options = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = client
            .get(format!("{base}/v1/models"))
            .query(&[("limit", "1000")])
            .bearer_auth(&credential.bearer)
            .header("anthropic-version", "2023-06-01");
        if let Some(after) = &after {
            request = request.query(&[("after_id", after.as_str())]);
        }
        let request = with_credential_headers(request, &credential);
        let page: ModelPage = fetch_list(request, "Claude models list").await?;
        options.extend(page.data.into_iter().map(claude_option));
        match page.last_id {
            Some(last) if page.has_more => after = Some(last),
            _ => break,
        }
    }
    Ok(options)
}

fn claude_option(model: ModelEntry) -> ModelOption {
    let id = format!("{CLAUDE_PREFIX}{}", model.id);
    ModelOption {
        label: model
            .display_name
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| model.id.clone()),
        tier: infer_tier(&id),
        id,
        backend: ModelBackend::Claude,
        installed: true,
    }
}

async fn plan_credential(
    resolver: &dyn CredentialResolver,
    provider: ProviderKind,
) -> Result<InferenceCredential, ReasonerError> {
    resolver
        .inference_credential(provider)
        .await
        .map_err(|e| ReasonerError::Api {
            status: 401,
            message: e.to_string(),
        })
}

fn list_client() -> Result<reqwest::Client, ReasonerError> {
    reqwest::Client::builder()
        .timeout(LIST_TIMEOUT)
        .build()
        .map_err(|e| ReasonerError::Internal(format!("http client: {}", ErrorChain(&e))))
}

fn with_credential_headers(
    mut request: reqwest::RequestBuilder,
    credential: &InferenceCredential,
) -> reqwest::RequestBuilder {
    for (name, value) in &credential.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    request
}

/// Send a models-list request and decode its JSON body; `label` prefixes
/// error messages (e.g. `"Claude models list"`).
async fn fetch_list<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    label: &str,
) -> Result<T, ReasonerError> {
    let response = request
        .send()
        .await
        .map_err(|e| ReasonerError::Request(ErrorChain(&e.without_url()).to_string()))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(ReasonerError::Api {
            status: status.as_u16(),
            message: format!("{label}: {}", crate::truncate_body(body.trim(), 300)),
        });
    }
    response
        .json()
        .await
        .map_err(|e| ReasonerError::Parse(format!("{label}: {}", ErrorChain(&e))))
}

#[derive(Deserialize)]
struct OpenRouterList {
    #[serde(default)]
    data: Vec<OpenRouterModel>,
}

#[derive(Deserialize)]
struct OpenRouterModel {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context_length: Option<u64>,
    #[serde(default)]
    pricing: Option<OpenRouterPricing>,
    #[serde(default)]
    top_provider: Option<OpenRouterTopProvider>,
    #[serde(default)]
    supported_parameters: Vec<String>,
}

/// USD per token, as decimal strings; `"-1"` means variable pricing.
#[derive(Deserialize)]
struct OpenRouterPricing {
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    completion: Option<String>,
    #[serde(default)]
    input_cache_read: Option<String>,
    #[serde(default)]
    input_cache_write: Option<String>,
}

#[derive(Deserialize)]
struct OpenRouterTopProvider {
    #[serde(default)]
    max_completion_tokens: Option<u64>,
}

/// Models the user's OpenRouter key can call with tools, as
/// `openrouter/<slug>` selector entries, with the limits and prices
/// OpenRouter lists for them.
///
/// # Errors
///
/// Fails when no OpenRouter key is linked, or the models list rejects or
/// cannot be reached.
pub async fn fetch_openrouter_models(
    resolver: &dyn CredentialResolver,
) -> Result<Vec<(ModelOption, LiveModelInfo)>, ReasonerError> {
    fetch_openrouter_models_from(resolver, &crate::anthropic::openrouter_api_base()).await
}

async fn fetch_openrouter_models_from(
    resolver: &dyn CredentialResolver,
    base_url: &str,
) -> Result<Vec<(ModelOption, LiveModelInfo)>, ReasonerError> {
    let credential = plan_credential(resolver, ProviderKind::OpenRouter).await?;
    let client = list_client()?;
    let base = base_url.trim_end_matches('/');

    let request = client
        .get(format!("{base}/v1/models"))
        .bearer_auth(&credential.bearer);
    let request = with_credential_headers(request, &credential);
    let list: OpenRouterList = fetch_list(request, "OpenRouter models list").await?;
    Ok(list
        .data
        .into_iter()
        .filter(|m| m.supported_parameters.iter().any(|p| p == "tools"))
        .map(openrouter_entry)
        .collect())
}

fn openrouter_entry(model: OpenRouterModel) -> (ModelOption, LiveModelInfo) {
    let id = format!("{OPENROUTER_PREFIX}{}", model.id);
    let info = LiveModelInfo {
        context_window: model.context_length,
        max_output: model
            .top_provider
            .and_then(|p| p.max_completion_tokens)
            .map(|tokens| u32::try_from(tokens).unwrap_or(u32::MAX)),
        price: model.pricing.as_ref().and_then(openrouter_price),
    };
    let option = ModelOption {
        label: model.name.filter(|n| !n.is_empty()).unwrap_or(model.id),
        tier: infer_tier(&id),
        id,
        backend: ModelBackend::OpenRouter,
        installed: true,
    };
    (option, info)
}

/// Per-million price, or `None` unless both prompt and completion are
/// known; missing cache prices fall back to the prompt price.
fn openrouter_price(pricing: &OpenRouterPricing) -> Option<LivePrice> {
    let input = per_million(pricing.prompt.as_deref())?;
    let output = per_million(pricing.completion.as_deref())?;
    Some(LivePrice {
        input,
        output,
        cache_write: per_million(pricing.input_cache_write.as_deref()).unwrap_or(input),
        cache_read: per_million(pricing.input_cache_read.as_deref()).unwrap_or(input),
    })
}

/// A USD-per-token string as USD per million tokens; negative (variable)
/// or unparseable prices are unknown.
fn per_million(per_token: Option<&str>) -> Option<f64> {
    per_token?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v * 1_000_000.0)
}
