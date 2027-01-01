//! Provider factory for Aura.
//!
//! The main wire client is Anthropic-shaped. It talks to `aura-gateway`
//! (the Aura proxy) with a per-request JWT and, for the terminal UI only
//! via [`routed_provider`], to a local Anthropic-compatible server
//! (Ollama), to the Anthropic API with a Claude plan, to OpenRouter's
//! Anthropic-compatible Messages API with an OpenRouter key, and — through
//! the Responses client — to OpenAI with a ChatGPT plan. For tests,
//! [`mock_provider`] returns a fixture-friendly `MockProvider`.
//!
//! Per-session overrides — model, fallback model, prompt-caching toggle —
//! arrive on the wire as `aura_core_protocol::SessionModelOverrides` and are
//! converted by callers into [`SessionOverrides`] before invoking
//! [`with_session_overrides`].

use std::sync::Arc;

use aura_core_auth::{CredentialResolver, ProviderKind};
use tracing::info;

use crate::anthropic::{AnthropicConfig, AnthropicProvider, ReasoningOrigin};
use crate::credentialed::CredentialedProvider;
use crate::error::ReasonerError;
use crate::mock::MockProvider;
use crate::openai_responses::OpenAiResponsesProvider;
use crate::plan_pool::{PlanBook, PlanPool};
use crate::routed::RoutedProvider;
use crate::ModelProvider;

/// Result of a provider selection.
pub struct ProviderSelection {
    /// Shared, thread-safe provider instance.
    pub provider: Arc<dyn ModelProvider + Send + Sync>,
    /// Human-readable provider name used for logging / status display.
    pub name: String,
}

/// Per-session overrides extracted from `SessionModelOverrides` on the wire.
///
/// These three values are the only knobs that still mean anything once
/// the LLM path is collapsed to "always proxy through aura-gateway with
/// JWT". Everything else is server-side env config or a per-request
/// header.
#[derive(Debug, Clone, Default)]
pub struct SessionOverrides {
    pub default_model: Option<String>,
    pub fallback_model: Option<String>,
    pub prompt_caching_enabled: Option<bool>,
    /// Stable cache key forwarded to OpenAI-family upstreams as
    /// `prompt_cache_key`. See `aura_model::ModelRequest::prompt_cache_key`.
    pub prompt_cache_key: Option<String>,
    /// Retention hint paired with `prompt_cache_key`. Wire values are
    /// `"in_memory"` or `"24h"`.
    pub prompt_cache_retention: Option<String>,
}

/// Build the default router-backed provider from environment variables.
///
/// Wraps [`AnthropicConfig::from_env`] + [`AnthropicProvider::new`].
///
/// # Errors
///
/// Returns [`ReasonerError`] if HTTP client construction fails.
pub fn default_provider() -> Result<ProviderSelection, ReasonerError> {
    let cfg = AnthropicConfig::from_env();
    info!(
        base_url = %cfg.base_url,
        default_model = %cfg.default_model,
        "LLM provider ready (router-backed proxy)"
    );
    let provider = AnthropicProvider::new(cfg)?;
    Ok(ProviderSelection {
        provider: Arc::new(provider),
        name: "anthropic".to_string(),
    })
}

/// Build a provider with per-session overrides applied to the env-default
/// config.
///
/// # Errors
///
/// Returns [`ReasonerError`] only if HTTP client construction fails.
pub fn with_session_overrides(
    overrides: SessionOverrides,
) -> Result<ProviderSelection, ReasonerError> {
    let mut cfg = AnthropicConfig::from_env();
    if let Some(model) = overrides.default_model.filter(|v| !v.trim().is_empty()) {
        cfg.default_model = model;
    }
    if let Some(fallback) = overrides
        .fallback_model
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        cfg.fallback_model = Some(fallback);
    }
    if let Some(caching) = overrides.prompt_caching_enabled {
        cfg.prompt_caching_enabled = caching;
    }
    info!(
        base_url = %cfg.base_url,
        default_model = %cfg.default_model,
        prompt_caching_enabled = cfg.prompt_caching_enabled,
        "LLM provider ready (session overrides applied)"
    );
    let provider = AnthropicProvider::new(cfg)?;
    Ok(ProviderSelection {
        provider: Arc::new(provider),
        name: "anthropic".to_string(),
    })
}

/// Build the terminal provider. `local/*` models go to the local
/// Anthropic-compatible server (Ollama), `claude/*` and `chatgpt/*` to
/// the user's linked plan and `openrouter/*` to OpenRouter's
/// Anthropic-compatible Messages API with the user's OpenRouter key, all
/// via `subscriptions`; everything else goes to aura-gateway. Without a
/// resolver, plan and OpenRouter models fail with an auth error. What the
/// plans' calls tell of their accounts is kept in memory only; see
/// [`routed_provider_with`].
///
/// # Errors
///
/// Returns [`ReasonerError`] if HTTP client construction fails.
pub fn routed_provider(
    subscriptions: Option<Arc<dyn CredentialResolver>>,
) -> Result<ProviderSelection, ReasonerError> {
    routed_provider_with(subscriptions, Arc::new(PlanBook::in_memory()))
}

/// [`routed_provider`], keeping what the plans' calls tell of their
/// linked accounts in `book` ([`crate::plan_pool`]).
///
/// # Errors
///
/// Returns [`ReasonerError`] if HTTP client construction fails.
pub fn routed_provider_with(
    subscriptions: Option<Arc<dyn CredentialResolver>>,
    book: Arc<PlanBook>,
) -> Result<ProviderSelection, ReasonerError> {
    let local_cfg = AnthropicConfig::local_from_env();
    let router_cfg = AnthropicConfig::from_env();
    info!(
        local_url = %local_cfg.base_url,
        router_url = %router_cfg.base_url,
        plans = subscriptions.is_some(),
        "LLM provider ready (local + router-backed proxy)"
    );
    let local = AnthropicProvider::new(local_cfg)?
        .with_sse_for_all_models()
        .with_reasoning_origin(ReasoningOrigin::Local);
    let router = AnthropicProvider::new(router_cfg)?;
    let mut routed = RoutedProvider::new(Arc::new(local), Arc::new(router))
        .with_plan_limit_fallback(crate::PlanLimitFallback::from_env());
    if let Some(resolver) = subscriptions {
        let claude = AnthropicProvider::new(AnthropicConfig::anthropic_direct())?
            .without_router_body_extensions();
        let openrouter = AnthropicProvider::new(AnthropicConfig::openrouter())?
            .with_sse_for_all_models()
            .without_router_body_extensions()
            .with_reasoning_origin(ReasoningOrigin::OpenRouter);
        routed = routed
            .with_claude(Arc::new(PlanPool::new(
                ProviderKind::Claude,
                Arc::new(claude),
                resolver.clone(),
                book.clone(),
            )))
            .with_chatgpt(Arc::new(PlanPool::new(
                ProviderKind::Chatgpt,
                Arc::new(OpenAiResponsesProvider::from_env()?),
                resolver.clone(),
                book.clone(),
            )))
            .with_grok(Arc::new(PlanPool::new(
                ProviderKind::Grok,
                Arc::new(OpenAiResponsesProvider::grok()?),
                resolver.clone(),
                book,
            )))
            .with_openrouter(Arc::new(CredentialedProvider::new(
                ProviderKind::OpenRouter,
                Arc::new(openrouter),
                resolver,
            )));
    }
    Ok(ProviderSelection {
        provider: Arc::new(routed),
        name: "aura".to_string(),
    })
}

/// Build a mock-backed provider for tests and offline boot. Never fails.
#[must_use]
pub fn mock_provider() -> ProviderSelection {
    ProviderSelection {
        provider: Arc::new(MockProvider::simple_response("Mock provider (tests only)")),
        name: "mock".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_provider_returns_mock() {
        let selection = mock_provider();
        assert_eq!(selection.name, "mock");
        assert_eq!(selection.provider.name(), "mock");
    }

    #[test]
    fn default_provider_returns_anthropic_or_error() {
        std::env::set_var("AURA_GATEWAY_URL", "http://127.0.0.1:3999");
        let selection = default_provider().expect("default_provider");
        assert_eq!(selection.name, "anthropic");
        assert_eq!(selection.provider.name(), "anthropic");
    }

    #[test]
    fn with_session_overrides_applies_default_model() {
        std::env::set_var("AURA_GATEWAY_URL", "http://127.0.0.1:3999");
        let selection = with_session_overrides(SessionOverrides {
            default_model: Some("aura-claude-sonnet-4-6".to_string()),
            fallback_model: None,
            prompt_caching_enabled: Some(true),
            prompt_cache_key: None,
            prompt_cache_retention: None,
        })
        .expect("with_session_overrides");
        assert_eq!(selection.provider.name(), "anthropic");
    }

    #[test]
    fn with_session_overrides_ignores_blank_strings() {
        std::env::set_var("AURA_GATEWAY_URL", "http://127.0.0.1:3999");
        let selection = with_session_overrides(SessionOverrides {
            default_model: Some("   ".to_string()),
            fallback_model: Some("".to_string()),
            prompt_caching_enabled: None,
            prompt_cache_key: None,
            prompt_cache_retention: None,
        })
        .expect("with_session_overrides");
        assert_eq!(selection.provider.name(), "anthropic");
    }
}
