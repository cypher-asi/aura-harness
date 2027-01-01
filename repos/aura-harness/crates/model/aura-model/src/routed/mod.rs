//! Provider that dispatches each request by its model id (see
//! [`crate::model_catalog`]): `local/*` to the local model server,
//! `claude/*` and `chatgpt/*` to the user's linked plan, `openrouter/*`
//! to OpenRouter with the user's OpenRouter key, everything else to
//! aura-gateway. Routes never fall back to one another, so the billing
//! target is always the one the user picked, with one opt-in exception:
//! a `claude/*` call whose plan hit its limit may run on its aura-gateway
//! twin, billed to zOS ([`crate::plan_fallback`], see [`fallback`]).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::model_catalog::{backend_for, local_model_name, ModelBackend, GATE_MODEL_ID};
use crate::plan_fallback::{router_twin, PlanLimitFallback};
use crate::{
    ModelName, ModelProvider, ModelRequest, ModelResponse, ReasonerError, ResponseEventStream,
    StreamEventStream,
};

pub(crate) mod fallback;

use fallback::Sender;

type SharedProvider = Arc<dyn ModelProvider + Send + Sync>;

/// The clock the plan-limit fallback reads, in Unix seconds.
type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Routes requests to the backend their model id names.
pub struct RoutedProvider {
    local: SharedProvider,
    router: SharedProvider,
    claude: Option<SharedProvider>,
    chatgpt: Option<SharedProvider>,
    grok: Option<SharedProvider>,
    openrouter: Option<SharedProvider>,
    /// Where a `claude/*` call goes at its plan's limit, for requests
    /// that don't say
    plan_fallback: PlanLimitFallback,
    /// When the Claude plan's limit resets, in Unix seconds, while
    /// opted-in calls run on their twins
    fallback_until: Mutex<Option<u64>>,
    clock: Clock,
}

impl RoutedProvider {
    /// Combine a local provider and a router provider.
    #[must_use]
    pub fn new(local: SharedProvider, router: SharedProvider) -> Self {
        Self {
            local,
            router,
            claude: None,
            chatgpt: None,
            grok: None,
            openrouter: None,
            plan_fallback: PlanLimitFallback::Off,
            fallback_until: Mutex::new(None),
            clock: Arc::new(crate::limit::now_unix),
        }
    }

    /// Send `claude/*` calls whose request doesn't say otherwise to
    /// `fallback` once the plan's limit is reached.
    #[must_use]
    pub const fn with_plan_limit_fallback(mut self, fallback: PlanLimitFallback) -> Self {
        self.plan_fallback = fallback;
        self
    }

    /// Read the time from `clock` (Unix seconds); for tests.
    #[doc(hidden)]
    #[must_use]
    pub fn with_clock(mut self, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Serve `claude/*` models with `provider`.
    #[must_use]
    pub fn with_claude(mut self, provider: SharedProvider) -> Self {
        self.claude = Some(provider);
        self
    }

    /// Serve `chatgpt/*` models with `provider`.
    #[must_use]
    pub fn with_chatgpt(mut self, provider: SharedProvider) -> Self {
        self.chatgpt = Some(provider);
        self
    }

    /// Serve `grok/*` models with `provider`.
    #[must_use]
    pub fn with_grok(mut self, provider: SharedProvider) -> Self {
        self.grok = Some(provider);
        self
    }

    /// Serve `openrouter/*` models with `provider`.
    #[must_use]
    pub fn with_openrouter(mut self, provider: SharedProvider) -> Self {
        self.openrouter = Some(provider);
        self
    }

    /// Pick the backend for `request`, rewriting local requests so the
    /// local server sees its own model name and never receives the JWT.
    /// The twin `request` falls back to at its plan's limit: only for a
    /// `claude/*` model with a twin, when the fallback is chosen and the
    /// request carries the zOS sign-in the twin is billed to.
    fn fallback_twin(&self, request: &ModelRequest) -> Option<String> {
        let chosen = request.plan_limit_fallback.unwrap_or(self.plan_fallback);
        let signed_in = request
            .auth_token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty());
        let claude = backend_for(request.model.as_str()) == ModelBackend::Claude;
        if chosen != PlanLimitFallback::Zos || !signed_in || !claude {
            return None;
        }
        router_twin(request.model.as_str())
    }

    /// Send `request` with `send` to its route, falling back to the
    /// twin when [`Self::fallback_twin`] gives one.
    async fn dispatch<T: Send>(
        &self,
        request: ModelRequest,
        send: Sender<T>,
    ) -> Result<T, ReasonerError> {
        match self.fallback_twin(&request) {
            Some(twin) => fallback::run(self, request, twin, send).await,
            None => {
                let (provider, request) = self.route(request)?;
                send(provider, request).await
            }
        }
    }

    fn route(
        &self,
        mut request: ModelRequest,
    ) -> Result<(&dyn ModelProvider, ModelRequest), ReasonerError> {
        if request.model.as_str() == GATE_MODEL_ID {
            return Err(ReasonerError::Internal(
                "`gate` must be resolved to a model before a request is sent".to_string(),
            ));
        }
        let backend = backend_for(request.model.as_str());
        let subscription = match backend {
            ModelBackend::Local => {
                if let Some(name) = local_model_name(request.model.as_str()) {
                    request.model = ModelName::from(name);
                }
                request.auth_token = None;
                request.upstream_provider_family = None;
                return Ok((self.local.as_ref(), request));
            }
            ModelBackend::Router => return Ok((self.router.as_ref(), request)),
            ModelBackend::Claude => self.claude.as_deref(),
            ModelBackend::Chatgpt => self.chatgpt.as_deref(),
            ModelBackend::Grok => self.grok.as_deref(),
            ModelBackend::OpenRouter => self.openrouter.as_deref(),
        };
        subscription
            .map(|provider| (provider as &dyn ModelProvider, request))
            .ok_or_else(|| ReasonerError::Api {
                status: 401,
                message: format!(
                    "{} models are not available in this session",
                    backend.label()
                ),
            })
    }
}

#[async_trait]
impl ModelProvider for RoutedProvider {
    fn name(&self) -> &'static str {
        "aura"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        self.dispatch(request, fallback::send_complete).await
    }

    async fn complete_streaming(
        &self,
        request: ModelRequest,
    ) -> Result<StreamEventStream, ReasonerError> {
        self.dispatch(request, fallback::send_streaming).await
    }

    async fn complete_response_stream(
        &self,
        request: ModelRequest,
    ) -> Result<ResponseEventStream, ReasonerError> {
        self.dispatch(request, fallback::send_response_stream).await
    }

    async fn health_check(&self) -> bool {
        self.router.health_check().await
    }
}
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod tests;
