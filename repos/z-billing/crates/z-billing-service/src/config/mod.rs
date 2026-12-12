//! Service configuration.

use z_billing_core::PricingConfig;

mod cors;
mod secrets;
mod service_keys;

pub use cors::CorsOrigins;
pub use service_keys::{ServiceKey, ServiceKeys, ServiceScope, ServiceScopes};

/// The largest usage charge one request may debit, by default: $50,
/// about twice the dearest single model call or video the gateway sells.
pub const DEFAULT_MAX_USAGE_COST_CENTS: i64 = 5000;

/// Service configuration loaded from environment variables.
///
/// `Debug` redacts every secret, so the config can be logged.
#[derive(Clone)]
pub struct ServiceConfig {
    /// Address to listen on (default: "0.0.0.0:8080").
    pub listen_addr: String,

    /// PostgreSQL connection string; the service needs it to start.
    pub database_url: Option<String>,

    /// Auth0 / ZID domain for JWKS RS256 validation.
    pub auth_base_url: String,

    /// Expected JWT audience (default: "z-billing").
    pub auth_audience: String,

    /// Shared secret for HS256 token validation (same as aura-network/zOS).
    pub auth_cookie_secret: Option<String>,

    /// The shared service API key (`SERVICE_API_KEY`): every service
    /// route, under the name the caller gives.
    pub service_api_key: Option<String>,

    /// Per-service keys (`SERVICE_API_KEYS`), each bound to its service
    /// and scopes.
    pub service_keys: ServiceKeys,

    /// The largest cost one usage event may debit (`MAX_USAGE_COST_CENTS`).
    pub max_usage_cost_cents: i64,

    /// Admin API key for admin-only endpoints (e.g., adding credits).
    pub admin_api_key: Option<String>,

    /// Lago API URL (optional).
    pub lago_api_url: Option<String>,

    /// Lago API key (optional).
    pub lago_api_key: Option<String>,

    /// Lago webhook signature secret (optional).
    pub lago_webhook_secret: Option<String>,

    /// Stripe API key (optional).
    pub stripe_api_key: Option<String>,

    /// Stripe webhook secret (optional).
    pub stripe_webhook_secret: Option<String>,

    /// Frontend URL for checkout redirects.
    pub frontend_url: String,

    /// CORS allowed origins (`CORS_ORIGINS`).
    pub cors_origins: CorsOrigins,

    /// Maximum request body size in bytes.
    pub max_body_bytes: usize,

    /// Request timeout in seconds.
    pub request_timeout_seconds: u64,

    /// Pricing configuration.
    pub pricing: PricingConfig,

    /// Lago organization ID (for reference).
    pub lago_organization_id: Option<String>,

    /// zOS API URL for syncing pro status (optional).
    pub zos_api_url: Option<String>,

    /// zOS API internal service token (optional).
    pub zos_api_internal_token: Option<String>,

    /// Mixpanel project token for server-side analytics (optional).
    pub mixpanel_token: Option<String>,

    /// Anthropic Admin API key used for authoritative daily cost sync.
    pub anthropic_admin_api_key: Option<String>,
}

impl ServiceConfig {
    /// Load configuration from environment variables and secrets files.
    ///
    /// Reads `.secrets/*.json` with blocking I/O; call it once at startup.
    #[must_use]
    pub fn from_env() -> Self {
        let lago = secrets::load_lago();
        let stripe = secrets::load_stripe();
        let defaults = Self::default();
        Self {
            listen_addr: env_or("LISTEN_ADDR", defaults.listen_addr),
            database_url: env_opt("DATABASE_URL"),
            auth_base_url: env_or("AUTH_BASE_URL", defaults.auth_base_url),
            auth_audience: env_or("AUTH_AUDIENCE", defaults.auth_audience),
            auth_cookie_secret: env_opt("AUTH_COOKIE_SECRET"),
            service_api_key: env_opt("SERVICE_API_KEY"),
            service_keys: ServiceKeys::parse(env_opt("SERVICE_API_KEYS").as_deref()),
            max_usage_cost_cents: env_parse("MAX_USAGE_COST_CENTS", defaults.max_usage_cost_cents),
            admin_api_key: env_opt("ADMIN_API_KEY"),
            lago_api_url: lago.api_url,
            lago_api_key: lago.api_key,
            lago_webhook_secret: lago.webhook_secret,
            lago_organization_id: lago.organization_id,
            stripe_api_key: stripe.api_key,
            stripe_webhook_secret: stripe.webhook_secret,
            frontend_url: env_or("FRONTEND_URL", defaults.frontend_url),
            cors_origins: CorsOrigins::parse(env_opt("CORS_ORIGINS").as_deref()),
            max_body_bytes: env_parse("MAX_BODY_BYTES", defaults.max_body_bytes),
            request_timeout_seconds: env_parse(
                "REQUEST_TIMEOUT_SECONDS",
                defaults.request_timeout_seconds,
            ),
            pricing: defaults.pricing,
            zos_api_url: env_opt("ZOS_API_URL"),
            zos_api_internal_token: env_opt("ZOS_API_INTERNAL_TOKEN"),
            mixpanel_token: env_opt("MIXPANEL_PROJECT_TOKEN"),
            anthropic_admin_api_key: env_opt("ANTHROPIC_ADMIN_API_KEY"),
        }
    }
}

/// A variable's value, unless it is unset or empty.
fn env_opt(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

fn env_or(name: &str, default: String) -> String {
    env_opt(name).unwrap_or(default)
}

/// A variable parsed as `T`; unset or unparseable gives `default`, the
/// latter with a warning.
fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
    let Some(raw) = env_opt(name) else {
        return default;
    };
    raw.parse().unwrap_or_else(|_| {
        tracing::warn!(variable = name, value = %raw, "Unparseable setting; using the default");
        default
    })
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            listen_addr: "0.0.0.0:8080".into(),
            database_url: None,
            auth_base_url: "https://zid.zero.tech".into(),
            auth_audience: "z-billing".into(),
            auth_cookie_secret: None,
            service_api_key: None,
            service_keys: ServiceKeys::default(),
            max_usage_cost_cents: DEFAULT_MAX_USAGE_COST_CENTS,
            admin_api_key: None,
            lago_api_url: None,
            lago_api_key: None,
            lago_webhook_secret: None,
            lago_organization_id: None,
            stripe_api_key: None,
            stripe_webhook_secret: None,
            frontend_url: "http://localhost:3000".into(),
            cors_origins: CorsOrigins::Unset,
            max_body_bytes: 1024 * 1024,
            request_timeout_seconds: 30,
            pricing: PricingConfig::default(),
            zos_api_url: None,
            zos_api_internal_token: None,
            mixpanel_token: None,
            anthropic_admin_api_key: None,
        }
    }
}

/// `set` or `unset`, for a secret in `Debug` output.
fn redacted(secret: Option<&String>) -> &'static str {
    if secret.is_some() {
        "<set>"
    } else {
        "<unset>"
    }
}

impl std::fmt::Debug for ServiceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceConfig")
            .field("listen_addr", &self.listen_addr)
            .field("database_url", &redacted(self.database_url.as_ref()))
            .field("auth_base_url", &self.auth_base_url)
            .field("auth_audience", &self.auth_audience)
            .field(
                "auth_cookie_secret",
                &redacted(self.auth_cookie_secret.as_ref()),
            )
            .field("service_api_key", &redacted(self.service_api_key.as_ref()))
            .field("service_keys", &self.service_keys)
            .field("max_usage_cost_cents", &self.max_usage_cost_cents)
            .field("admin_api_key", &redacted(self.admin_api_key.as_ref()))
            .field("lago_api_url", &self.lago_api_url)
            .field("lago_api_key", &redacted(self.lago_api_key.as_ref()))
            .field(
                "lago_webhook_secret",
                &redacted(self.lago_webhook_secret.as_ref()),
            )
            .field("lago_organization_id", &self.lago_organization_id)
            .field("stripe_api_key", &redacted(self.stripe_api_key.as_ref()))
            .field(
                "stripe_webhook_secret",
                &redacted(self.stripe_webhook_secret.as_ref()),
            )
            .field("frontend_url", &self.frontend_url)
            .field("cors_origins", &self.cors_origins)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("request_timeout_seconds", &self.request_timeout_seconds)
            .field("zos_api_url", &self.zos_api_url)
            .field(
                "zos_api_internal_token",
                &redacted(self.zos_api_internal_token.as_ref()),
            )
            .field("mixpanel_token", &redacted(self.mixpanel_token.as_ref()))
            .field(
                "anthropic_admin_api_key",
                &redacted(self.anthropic_admin_api_key.as_ref()),
            )
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::ServiceConfig;

    #[test]
    fn debug_never_prints_a_secret() {
        let config = ServiceConfig {
            database_url: Some("postgres://u:db-password@h/d".into()),
            auth_cookie_secret: Some("cookie-secret".into()),
            service_api_key: Some("service-key".into()),
            service_keys: super::ServiceKeys::parse(Some("aura-gateway:usage=gateway-key")),
            admin_api_key: Some("admin-key".into()),
            lago_api_key: Some("lago-key".into()),
            lago_webhook_secret: Some("lago-hook".into()),
            stripe_api_key: Some("sk_live_x".into()),
            stripe_webhook_secret: Some("whsec_x".into()),
            zos_api_internal_token: Some("zos-token".into()),
            mixpanel_token: Some("mixpanel-token".into()),
            anthropic_admin_api_key: Some("sk-ant-admin".into()),
            ..ServiceConfig::default()
        };
        let printed = format!("{config:?}");
        for secret in [
            "db-password",
            "cookie-secret",
            "service-key",
            "gateway-key",
            "admin-key",
            "lago-key",
            "lago-hook",
            "sk_live_x",
            "whsec_x",
            "zos-token",
            "mixpanel-token",
            "sk-ant-admin",
        ] {
            assert!(!printed.contains(secret), "{secret} in {printed}");
        }
        assert!(printed.contains("<set>"));
    }
}
