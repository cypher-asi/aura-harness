/// Anthropic-shaped LLM provider configuration.
///
/// All requests are routed through `aura-router` (the Aura proxy). Auth is
/// per-request JWT via `ModelRequest.auth_token`; there is no API key on
/// this struct and no provider-direct path.
#[derive(Debug, Clone)]
pub struct AnthropicConfig {
    /// Default model to use.
    pub default_model: String,
    /// Buffered request / streaming header and idle timeout in milliseconds.
    /// Streaming activity resets the idle deadline; it is not a total-run cap.
    pub timeout_ms: u64,
    /// Maximum retries per model before falling back.
    ///
    /// Overridable via `AURA_LLM_MAX_RETRIES`. Default 8 to give the
    /// per-tool-call streaming retry loop a meaningful budget when a 5xx
    /// hits mid-stream.
    pub max_retries: u32,
    /// Initial backoff before the first retry, in milliseconds. Doubled on
    /// each subsequent retry up to `backoff_cap_ms`. Overridable via
    /// `AURA_LLM_BACKOFF_INITIAL_MS`.
    pub backoff_initial_ms: u64,
    /// Maximum backoff between retries, in milliseconds. Overridable via
    /// `AURA_LLM_BACKOFF_CAP_MS`.
    pub backoff_cap_ms: u64,
    /// Longest wait, in seconds, a 429 is retried through; one asking
    /// for longer is a reached limit and fails at once. Overridable via
    /// `AURA_LLM_MAX_RETRY_WAIT_SECS`.
    pub max_retry_wait_secs: u64,
    /// Minimum spacing between outbound `/v1/messages` requests, in
    /// milliseconds. `0` disables throttling.
    ///
    /// This is process-wide in the provider implementation. It is primarily
    /// for local/eval automation that routes through the public managed
    /// router edge, where dense agent-loop request bursts can be blocked by
    /// the WAF before aura-router can return a canonical 429/400.
    pub min_request_interval_ms: u64,
    /// The Aura gateway's base URL. Read from `AURA_GATEWAY_URL`, or the
    /// older `AURA_ROUTER_URL`; defaults to `https://aura-router.onrender.com`.
    pub base_url: String,
    /// Optional fallback model when the primary is overloaded (429/529).
    pub fallback_model: Option<String>,
    /// Whether Anthropic prompt-caching directives should be attached.
    pub prompt_caching_enabled: bool,
    /// Hard cap on the serialized `/v1/messages` request body, in
    /// bytes. When `> 0` and the body exceeds the cap, the request
    /// is shrunk in-place — first by truncating the largest text /
    /// `tool_result` payload in the last user message, then by
    /// dropping oldest non-system message pairs, then (last resort)
    /// by collapsing the conversation down to the latest user turn —
    /// so the body fits before it is forwarded to the router. `0`
    /// disables the cap entirely.
    ///
    /// **Default**: `524288` (512 KiB). This is a generous proactive
    /// budget that sits well below Cloudflare's effective wire limit
    /// for the managed router edge. Pre-emptive trimming here keeps
    /// the harness from triggering body-size WAF rules in the first
    /// place; the `403`-retry path then tightens the cap by 50% on
    /// each successive attempt, so a Cloudflare block deterministically
    /// converges on a body the edge will accept rather than burning
    /// the retry budget on the same oversized payload.
    ///
    /// Overridable via `AURA_LLM_EMERGENCY_BODY_CAP_BYTES`. Set to
    /// `0` to disable proactive trimming entirely (legacy behaviour).
    pub emergency_body_cap_bytes: usize,

    /// Maximum number of times a Cloudflare 403 may be retried with
    /// a progressively tighter body cap before the error is surfaced
    /// to the caller. Each retry shrinks the effective cap by 50%
    /// (multiplicatively) so a fixed-pattern WAF rule eventually
    /// drops below whatever threshold the edge is enforcing.
    ///
    /// Default `3`. Overridable via `AURA_LLM_CLOUDFLARE_MAX_RETRIES`.
    /// `0` disables 403 retries entirely (the first 403 surfaces as
    /// a terminal error).
    pub cloudflare_max_retries: u32,
}

/// Last-resort fallback model used **only** when `AURA_DEFAULT_MODEL` is
/// unset / blank during provider construction in [`AnthropicConfig::from_env`].
///
/// # Boundary
///
/// This is the lone surviving descendant of the old `aura_agent::DEFAULT_MODEL`
/// constant. It is intentionally narrow: nothing downstream of provider
/// configuration may reference it. In particular, the agent loop, the agent
/// runner, the scheduler, the worker, and the dev-loop / task-run automaton
/// paths must each receive an explicit, caller-selected model — silently
/// substituting this constant in those layers is exactly the regression that
/// shipped opus-4-6 instead of opus-4-7 to production.
///
/// If you find yourself reaching for this from outside the provider-factory
/// crate, plumb the model through the call site instead. (See
/// `crates/surface/aura-node/src/scheduler.rs`'s `AgentIdentityRegistry` for the
/// registry-backed pattern that supplies per-agent identity to the worker.)
pub const ENV_FALLBACK_MODEL: &str = "claude-opus-4-6";

impl AnthropicConfig {
    /// Build a config from environment variables.
    ///
    /// Reads:
    /// - `AURA_GATEWAY_URL`, or the older `AURA_ROUTER_URL` (default
    ///   `https://aura-router.onrender.com`)
    /// - `AURA_DEFAULT_MODEL` (default [`ENV_FALLBACK_MODEL`] = `claude-opus-4-6`)
    /// - `AURA_MODEL_TIMEOUT_MS` (default `300000`)
    /// - `AURA_LLM_MAX_RETRIES` (default `8`)
    /// - `AURA_LLM_BACKOFF_INITIAL_MS` (default `250`)
    /// - `AURA_LLM_BACKOFF_CAP_MS` (default `30000`)
    /// - `AURA_LLM_MIN_REQUEST_INTERVAL_MS` (default `0` = disabled)
    /// - `AURA_DEFAULT_FALLBACK_MODEL` (optional)
    /// - `AURA_DISABLE_PROMPT_CACHING` (`1`/`true`/`yes` disables caching)
    /// - `AURA_LLM_EMERGENCY_BODY_CAP_BYTES` (default `524288` = 512 KiB; `0` disables)
    /// - `AURA_LLM_CLOUDFLARE_MAX_RETRIES` (default `3`)
    ///
    /// Never errors — every field has a default.
    #[must_use]
    pub fn from_env() -> Self {
        let base_url =
            aura_config::gateway_env::gateway_var(&aura_config::gateway_env::GATEWAY_URL)
                .unwrap_or_else(|| "https://aura-router.onrender.com".to_string());

        let default_model = std::env::var("AURA_DEFAULT_MODEL")
            .or_else(|_| std::env::var("AURA_ANTHROPIC_MODEL"))
            .unwrap_or_else(|_| ENV_FALLBACK_MODEL.to_string());

        let timeout_ms = std::env::var("AURA_MODEL_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300_000);

        let fallback_model = std::env::var("AURA_DEFAULT_FALLBACK_MODEL")
            .or_else(|_| std::env::var("AURA_ANTHROPIC_FALLBACK_MODEL"))
            .ok()
            .filter(|s| !s.is_empty());

        let prompt_caching_enabled = !matches!(
            std::env::var("AURA_DISABLE_PROMPT_CACHING").ok().as_deref(),
            Some("1" | "true" | "TRUE" | "yes" | "YES")
        );

        let retry = aura_config::reasoner().llm_retry;
        let (max_retries, backoff_initial_ms, backoff_cap_ms) = retry.as_legacy_triple();
        let max_retry_wait_secs = retry.max_retry_wait.as_secs();
        let min_request_interval_ms: u64 = std::env::var("AURA_LLM_MIN_REQUEST_INTERVAL_MS")
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);

        // 512 KiB proactive default — generous enough to leave room
        // for prompt-caching headers + a full transcript on long
        // turns, tight enough to stay clear of the managed router's
        // body-size WAF rules. Reject negative / non-numeric values
        // silently (fall back to the default) so a typo in the env
        // never wedges the harness. `0` is a valid explicit "disable"
        // sentinel and is preserved as-is.
        let emergency_body_cap_bytes: usize = std::env::var("AURA_LLM_EMERGENCY_BODY_CAP_BYTES")
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(524_288);

        let cloudflare_max_retries: u32 = std::env::var("AURA_LLM_CLOUDFLARE_MAX_RETRIES")
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(3);

        Self {
            default_model,
            timeout_ms,
            max_retries,
            backoff_initial_ms,
            backoff_cap_ms,
            max_retry_wait_secs,
            min_request_interval_ms,
            base_url,
            fallback_model,
            prompt_caching_enabled,
            emergency_body_cap_bytes,
            cloudflare_max_retries,
        }
    }

    /// Build a config for a local Anthropic-compatible server (Ollama).
    ///
    /// Reads `AURA_LOCAL_MODEL_URL` (default `http://127.0.0.1:11434`) and
    /// `AURA_LOCAL_MODEL`. Router-edge protections (prompt caching, body
    /// cap, Cloudflare retries, fallback model) are disabled, and the
    /// timeout is doubled because CPU prompt processing can take minutes
    /// before the first token.
    #[must_use]
    pub fn local_from_env() -> Self {
        Self {
            base_url: crate::model_catalog::local_base_url(),
            timeout_ms: 600_000,
            max_retries: 2,
            fallback_model: None,
            prompt_caching_enabled: false,
            emergency_body_cap_bytes: 0,
            cloudflare_max_retries: 0,
            min_request_interval_ms: 0,
            ..Self::new(crate::model_catalog::default_local_model_id())
        }
    }

    /// Build a config for the public Anthropic API, used with a Claude
    /// plan credential. Reads `AURA_ANTHROPIC_API_URL` (default
    /// `https://api.anthropic.com`). Router-edge protections (body cap,
    /// Cloudflare retries, fallback model) are disabled.
    #[must_use]
    pub fn anthropic_direct() -> Self {
        let defaults = Self::from_env();
        Self {
            base_url: anthropic_api_base(),
            fallback_model: None,
            emergency_body_cap_bytes: 0,
            cloudflare_max_retries: 0,
            ..defaults
        }
    }

    /// Build a config for OpenRouter's Anthropic-compatible Messages API,
    /// used with the user's OpenRouter key. Reads `AURA_OPENROUTER_URL`
    /// (default `https://openrouter.ai/api`; the provider appends
    /// `/v1/messages`). Router-edge protections (body cap, Cloudflare
    /// retries, fallback model) are disabled.
    #[must_use]
    pub fn openrouter() -> Self {
        let defaults = Self::from_env();
        Self {
            base_url: openrouter_api_base(),
            fallback_model: None,
            emergency_body_cap_bytes: 0,
            cloudflare_max_retries: 0,
            ..defaults
        }
    }

    /// Build a config with an explicit default model. Other fields take
    /// the same defaults as [`from_env`].
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            default_model: model.into(),
            timeout_ms: 300_000,
            max_retries: 8,
            backoff_initial_ms: 250,
            backoff_cap_ms: 30_000,
            max_retry_wait_secs: 300,
            min_request_interval_ms: 0,
            base_url: "https://aura-router.onrender.com".to_string(),
            fallback_model: None,
            prompt_caching_enabled: true,
            emergency_body_cap_bytes: 524_288,
            cloudflare_max_retries: 3,
        }
    }
}

/// Public Anthropic API base: `AURA_ANTHROPIC_API_URL`, else
/// `https://api.anthropic.com`.
#[must_use]
pub fn anthropic_api_base() -> String {
    std::env::var("AURA_ANTHROPIC_API_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "https://api.anthropic.com".to_string())
}

/// OpenRouter API base for its Anthropic-compatible Messages endpoint:
/// `AURA_OPENROUTER_URL` (trimmed, trailing `/` removed), else
/// `https://openrouter.ai/api`.
///
/// Every request to it carries the user's OpenRouter key, so the
/// override is held to the same rule as OpenRouter sign-in
/// (`aura-auth-openrouter`): HTTPS, or plain HTTP only to a loopback
/// host, with no query or fragment. Any other value is ignored with a
/// warning and the production base is used, so a bad value can never
/// send the key in the clear.
#[must_use]
pub fn openrouter_api_base() -> String {
    const DEFAULT: &str = "https://openrouter.ai/api";
    let Some(value) = std::env::var("AURA_OPENROUTER_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
    else {
        return DEFAULT.to_string();
    };
    if is_safe_openrouter_base(&value) {
        value
    } else {
        tracing::warn!(
            value = %value,
            "AURA_OPENROUTER_URL must be HTTPS (or HTTP to a loopback host) without a query; using {DEFAULT}"
        );
        DEFAULT.to_string()
    }
}

/// Whether `base` may receive the OpenRouter key: see [`openrouter_api_base`].
fn is_safe_openrouter_base(base: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base) else {
        return false;
    };
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    let secure = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    secure && url.query().is_none() && url.fragment().is_none()
}

#[cfg(test)]
mod openrouter_base_tests {
    use super::is_safe_openrouter_base;

    #[test]
    fn only_https_or_loopback_http_may_carry_the_key() {
        assert!(is_safe_openrouter_base("https://openrouter.ai/api"));
        assert!(is_safe_openrouter_base("https://proxy.example/api"));
        assert!(is_safe_openrouter_base("http://127.0.0.1:8080/api"));
        assert!(is_safe_openrouter_base("http://localhost:8080/api"));
        assert!(!is_safe_openrouter_base("http://proxy.example/api"));
        assert!(!is_safe_openrouter_base("https://openrouter.ai/api?x=1"));
        assert!(!is_safe_openrouter_base("not a url"));
    }
}

#[cfg(test)]
mod env_backoff_tests {
    use super::*;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct EnvGuard {
        key: &'static str,
        prev: Option<String>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let prev = std::env::var(key).ok();
            std::env::set_var(key, value);
            Self { key, prev }
        }
        fn unset(key: &'static str) -> Self {
            let prev = std::env::var(key).ok();
            std::env::remove_var(key);
            Self { key, prev }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }

    fn with_env<F: FnOnce() -> AnthropicConfig>(f: F) -> AnthropicConfig {
        let _lock = ENV_LOCK.lock().expect("env lock poisoned");
        f()
    }

    #[test]
    fn backoff_fields_default_when_env_unset() {
        let cfg = with_env(|| {
            let mut overrides = aura_config::current();
            overrides.reasoner.llm_retry = aura_config::LlmRetryConfig::defaults();
            let _config_guard = aura_config::install_for_test(overrides);
            let _g4 = EnvGuard::unset("AURA_LLM_MIN_REQUEST_INTERVAL_MS");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.max_retries, 8, "default max_retries");
        assert_eq!(cfg.backoff_initial_ms, 250, "default backoff_initial_ms");
        assert_eq!(cfg.backoff_cap_ms, 30_000, "default backoff_cap_ms");
        assert_eq!(cfg.min_request_interval_ms, 0, "default request throttle");
    }

    #[test]
    fn backoff_fields_read_env_overrides() {
        let cfg = with_env(|| {
            let mut overrides = aura_config::current();
            overrides.reasoner.llm_retry = aura_config::LlmRetryConfig {
                max_retries: 12,
                backoff_initial: std::time::Duration::from_millis(500),
                backoff_cap: std::time::Duration::from_millis(60_000),
                max_retry_wait: std::time::Duration::from_secs(90),
            };
            let _config_guard = aura_config::install_for_test(overrides);
            let _g4 = EnvGuard::set("AURA_LLM_MIN_REQUEST_INTERVAL_MS", "2500");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.max_retries, 12);
        assert_eq!(cfg.backoff_initial_ms, 500);
        assert_eq!(cfg.backoff_cap_ms, 60_000);
        assert_eq!(cfg.max_retry_wait_secs, 90);
        assert_eq!(cfg.min_request_interval_ms, 2_500);
    }

    #[test]
    fn the_gateway_url_wins_over_the_router_url_it_replaces() {
        let both = with_env(|| {
            let _g0 = EnvGuard::set("AURA_GATEWAY_URL", "http://gateway.test");
            let _g1 = EnvGuard::set("AURA_ROUTER_URL", "http://router.test");
            AnthropicConfig::from_env()
        });
        assert_eq!(both.base_url, "http://gateway.test");
        let old = with_env(|| {
            let _g0 = EnvGuard::unset("AURA_GATEWAY_URL");
            let _g1 = EnvGuard::set("AURA_ROUTER_URL", "http://router.test");
            AnthropicConfig::from_env()
        });
        assert_eq!(
            old.base_url, "http://router.test",
            "the old name still works"
        );
    }

    #[test]
    fn from_env_uses_router_defaults_with_no_env() {
        let cfg = with_env(|| {
            let _g0 = EnvGuard::unset("AURA_GATEWAY_URL");
            let _g1 = EnvGuard::unset("AURA_ROUTER_URL");
            let _g2 = EnvGuard::unset("AURA_DEFAULT_MODEL");
            let _g3 = EnvGuard::unset("AURA_ANTHROPIC_MODEL");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.base_url, "https://aura-router.onrender.com");
        assert_eq!(cfg.default_model, "claude-opus-4-6");
    }

    #[test]
    fn emergency_body_cap_defaults_to_512kib() {
        let cfg = with_env(|| {
            let _g = EnvGuard::unset("AURA_LLM_EMERGENCY_BODY_CAP_BYTES");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.emergency_body_cap_bytes, 524_288);
    }

    #[test]
    fn emergency_body_cap_reads_env_value() {
        let cfg = with_env(|| {
            let _g = EnvGuard::set("AURA_LLM_EMERGENCY_BODY_CAP_BYTES", "1048576");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.emergency_body_cap_bytes, 1_048_576);
    }

    #[test]
    fn emergency_body_cap_zero_explicitly_disables() {
        let cfg = with_env(|| {
            let _g = EnvGuard::set("AURA_LLM_EMERGENCY_BODY_CAP_BYTES", "0");
            AnthropicConfig::from_env()
        });
        assert_eq!(
            cfg.emergency_body_cap_bytes, 0,
            "explicit `0` must be honoured as a disable sentinel"
        );
    }

    #[test]
    fn emergency_body_cap_garbage_value_falls_back_to_default() {
        let cfg = with_env(|| {
            let _g = EnvGuard::set("AURA_LLM_EMERGENCY_BODY_CAP_BYTES", "not-a-number");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.emergency_body_cap_bytes, 524_288);
    }

    #[test]
    fn cloudflare_max_retries_defaults_to_three() {
        let cfg = with_env(|| {
            let _g = EnvGuard::unset("AURA_LLM_CLOUDFLARE_MAX_RETRIES");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.cloudflare_max_retries, 3);
    }

    #[test]
    fn cloudflare_max_retries_reads_env_value() {
        let cfg = with_env(|| {
            let _g = EnvGuard::set("AURA_LLM_CLOUDFLARE_MAX_RETRIES", "5");
            AnthropicConfig::from_env()
        });
        assert_eq!(cfg.cloudflare_max_retries, 5);
    }
}
