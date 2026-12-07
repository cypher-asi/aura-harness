//! The billing reads over the gateway's `/v1/billing/*` routes, signed in
//! with the session's zOS token (`repos/aura-gateway/docs/api.md`,
//! Billing).
//!
//! The account is read first, because z-billing creates the billing
//! account on that read; the subscription, the history and the payments
//! are then read together. The account, the subscription or the history
//! failing fails the page; the payments fail on their own
//! ([`PaymentsView::Unavailable`]), and a user without a Stripe customer
//! (z-billing's `404`) simply has none.
//!
//! The subscription is changed over the gateway's `POST
//! /v1/billing/subscription/*` routes ([`Gateway::checkout`],
//! [`Gateway::portal`], [`Gateway::cancel`]); `actions` runs them.

use std::time::Duration;

use super::map::{self, Reads};
use super::wire::{
    AccountWire, ErrorWire, LinkWire, PaymentsWire, SubscriptionWire, TransactionsWire,
};
use aura_ui::events::{BillingUpdate, PaidPlan, PaymentsView};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;

/// How long one read may take, the gateway's own 10 s to z-billing
/// included.
const READ_TIMEOUT: Duration = Duration::from_secs(15);

/// How long connecting to the gateway may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Transactions the page loads.
pub(crate) const TRANSACTIONS_PAGE: u32 = 50;

/// Payments the page loads.
pub(crate) const PAYMENTS_PAGE: u32 = 10;

/// The gateway, and the token the reads sign in with.
pub(crate) struct Gateway {
    http: reqwest::Client,
    base: String,
    token: String,
}

/// Why a read failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReadError {
    /// The token was refused
    Unauthorized,
    /// The gateway has no such route: one deployed before billing
    NotServed,
    /// z-billing said the thing does not exist
    NotFound(String),
    /// A recognized deployment/configuration gap, never a provider diagnostic.
    Capability(&'static str),
    /// The gateway or z-billing could not be reached, or timed out
    Unavailable,
    /// Anything else, with what was said
    Other(String),
}

impl ReadError {
    /// What the page says about it.
    pub(crate) fn message(&self, base: &str) -> String {
        match self {
            Self::Unauthorized => {
                "Your zOS sign-in was not accepted. Sign out and in again in Profile › Overview."
                    .to_string()
            }
            Self::Capability(reason) => (*reason).into(),
            Self::NotServed => format!("The gateway at {base} does not serve billing yet."),
            Self::NotFound(why) => format!("No billing account was found: {why}"),
            Self::Unavailable => "Billing is unavailable right now.".to_string(),
            Self::Other(why) => format!("Billing could not be read: {why}"),
        }
    }

    /// What the page says when `what` (`Stripe Checkout could not be
    /// opened`) failed for this reason; z-billing's own words, such as
    /// `You already have a subscription.`, are shown as they are.
    pub(crate) fn action_message(&self, base: &str, what: &str) -> String {
        match self {
            Self::Unauthorized | Self::Unavailable | Self::Capability(_) => self.message(base),
            Self::NotServed => {
                format!("{what}: the gateway at {base} does not offer subscriptions yet.")
            }
            Self::NotFound(why) | Self::Other(why) => match why.as_str() {
                "You already have a subscription."
                | "No active subscription"
                | "No Stripe customer found." => format!("{what}: {why}"),
                // Provider errors can contain private session URLs and credentials.
                _ => format!("{what}: the billing service refused the request."),
            },
        }
    }
}

impl Gateway {
    /// The gateway at `base`, its reads signed in with `token`.
    pub(crate) fn new(base: &str, token: String) -> Result<Self, String> {
        let url = reqwest::Url::parse(base).ok().filter(|url| {
            let loopback = url.host_str().is_some_and(|host| {
                host == "localhost" || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip|ip.is_loopback())
            });
            (url.scheme() == "https" || (url.scheme() == "http" && loopback))
                && url.host_str().is_some() && url.username().is_empty() && url.password().is_none()
                && url.query().is_none() && url.fragment().is_none()
        }).ok_or_else(|| "Billing requires an HTTPS gateway URL (or HTTP loopback) without credentials, query or fragment.".to_owned())?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(READ_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| format!("Billing could not start a connection: {e}"))?;
        Ok(Self {
            http,
            base: url.as_str().trim_end_matches('/').to_string(),
            token,
        })
    }

    /// Read everything the page shows, mapped, usage counted back from
    /// `now_ms`.
    pub(crate) async fn load(&self, now_ms: i64) -> BillingUpdate {
        let account: AccountWire = match self.get("/v1/billing/account").await {
            Ok(account) => account,
            Err(error) => return self.failed(&error),
        };
        let transactions_path = format!("/v1/billing/transactions?limit={TRANSACTIONS_PAGE}");
        let payments_path = format!("/v1/billing/payments?limit={PAYMENTS_PAGE}");
        let (subscription, transactions, payments) = tokio::join!(
            self.get::<SubscriptionWire>("/v1/billing/subscription"),
            self.get::<TransactionsWire>(&transactions_path),
            self.get::<PaymentsWire>(&payments_path),
        );
        let reads = match (subscription, transactions) {
            (Ok(subscription), Ok(transactions)) => Reads {
                account,
                subscription,
                transactions,
                payments: payments_view(payments),
            },
            (Err(error), _) | (_, Err(error)) => return self.failed(&error),
        };
        BillingUpdate::Loaded(Box::new(map::snapshot(reads, now_ms)))
    }

    fn failed(&self, error: &ReadError) -> BillingUpdate {
        tracing::warn!(?error, "Billing read failed");
        BillingUpdate::Failed {
            message: error.message(&self.base),
        }
    }

    /// GET `path` on the gateway and read its JSON.
    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ReadError> {
        self.call(Method::GET, path, None).await
    }

    /// `method` `path` on the gateway, with `body` as JSON if any, and
    /// read its JSON.
    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, ReadError> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|_| ReadError::Unavailable)?;
        let status = response.status();
        let body = response.bytes().await.map_err(|_| ReadError::Unavailable)?;
        if status.is_success() {
            return serde_json::from_slice(&body)
                .map_err(|_| ReadError::Other("invalid billing response".into()));
        }
        Err(status_error(status, &body))
    }

    /// The subscription as z-billing has it now.
    pub(crate) async fn subscription(&self) -> Result<SubscriptionWire, ReadError> {
        self.get("/v1/billing/subscription").await
    }

    /// A Stripe Checkout link for `plan`. Nothing is charged until the
    /// user pays there.
    pub(crate) async fn checkout(&self, plan: PaidPlan) -> Result<String, ReadError> {
        let body = serde_json::json!({ "plan": plan.id() });
        let link: LinkWire = self
            .call(
                Method::POST,
                "/v1/billing/subscription/checkout",
                Some(body),
            )
            .await?;
        Ok(link.url)
    }

    /// A Stripe Customer Portal link, to change the plan or the card.
    pub(crate) async fn portal(&self) -> Result<String, ReadError> {
        let link: LinkWire = self
            .call(Method::POST, "/v1/billing/subscription/portal", None)
            .await?;
        Ok(link.url)
    }

    /// Cancel the subscription at the end of its period.
    pub(crate) async fn cancel(&self) -> Result<(), ReadError> {
        let _: serde::de::IgnoredAny = self
            .call(Method::POST, "/v1/billing/subscription/cancel", None)
            .await?;
        Ok(())
    }

    /// The gateway's address, for messages.
    pub(crate) fn base(&self) -> &str {
        &self.base
    }
}

/// The error a failed status and its body say.
fn status_error(status: StatusCode, body: &[u8]) -> ReadError {
    let error = serde_json::from_slice::<ErrorWire>(body)
        .ok()
        .map(|wire| wire.error);
    match (status, error.as_ref().map(|e| e.code.as_str())) {
        (StatusCode::NOT_IMPLEMENTED, _) => {
            return ReadError::Capability("The billing provider does not offer this operation.")
        }
        (StatusCode::SERVICE_UNAVAILABLE, Some("PAYMENTS_NOT_CONFIGURED")) => {
            return ReadError::Capability("Hosted payments are not configured.")
        }
        _ => {}
    }
    // Older gateways forwarded provider text. Accept only known, nonsecret literals.
    let said = error.map(|e| match e.message.as_str() {
        "No Stripe customer linked to account"
        | "No active subscription"
        | "You already have a subscription." => e.message,
        _ => "Billing request failed".into(),
    });
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ReadError::Unauthorized,
        // An error body is z-billing's; none is a route the gateway lacks.
        StatusCode::NOT_FOUND => said.map_or(ReadError::NotServed, ReadError::NotFound),
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT => {
            ReadError::Unavailable
        }
        _ => ReadError::Other(said.unwrap_or_else(|| status.to_string())),
    }
}

/// The payments, or why they could not be read: z-billing's `404` means
/// no Stripe customer, so none.
fn payments_view(read: Result<PaymentsWire, ReadError>) -> PaymentsView {
    match read {
        Ok(wire) => map::payments(&wire),
        Err(ReadError::Capability(why)) => PaymentsView::Unavailable(why.into()),
        Err(ReadError::NotFound(why)) if why == "No Stripe customer linked to account" => {
            PaymentsView::Listed {
                payments: Vec::new(),
                more: false,
            }
        }
        Err(_) => PaymentsView::Unavailable("Payments could not be read right now.".to_string()),
    }
}
