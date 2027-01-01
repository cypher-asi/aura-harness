//! Routes a plan's calls between the accounts linked to it.
//!
//! [`PlanPool`] serves `claude/*` or `chatgpt/*` for
//! [`crate::RoutedProvider`]. Each call goes to the account the
//! [`PlanBook`] ranks first: the conversation's own
//! ([`ModelRequest::plan_affinity`]) while it has room, else the one with
//! the most usage left as earlier calls' usage headers read. A call an
//! account refuses for a limit or for its sign-in goes on to the next
//! account, and the book keeps the limit until it resets. A call served
//! by another account than the conversation's, or than the one it was
//! sent to first, is announced with a [`PlanSwitchNotice`] through
//! [`crate::emit_retry`].
//!
//! ## Invariants
//!
//! - A call moves on only after a refusal that came before any of its
//!   answer: a limit ([`ReasonerError::LimitReached`]) or a refused
//!   sign-in (a 401 or 403, or no credential). Any other error is the
//!   call's.
//! - When every account refuses for a limit, the call fails with the
//!   limit of the account back soonest, so the zOS fallback and the user
//!   see when the plan can work again.
//! - A resolver that tells no accounts apart is used as one account,
//!   with no ranking and no book.

mod book;
mod fresh;
mod notice;

pub use book::{limits_model, AccountStatus, Hold, Limit, PlanBook, WindowReading, SWITCH_AT};
pub use notice::{usage_text, PlanSwitchNotice, SwitchReason, PLAN_SWITCH_STAGE, REASON_SWITCH};

use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use async_trait::async_trait;
use aura_core_auth::{name_accounts, CredentialResolver, PlanAccount, ProviderKind};
use aura_core_types::{Plan, PlanUsage};
use futures_util::StreamExt;
use tracing::{info, warn};

use crate::credentialed::auth_to_reasoner;
use crate::routed::fallback::{send_complete, send_streaming, Sender};
use crate::{
    emit_retry, LimitReached, ModelProvider, ModelRequest, ModelResponse, ReasonerError,
    ResponseEventStream, RetryInfo, StreamEvent, StreamEventStream,
};

type SharedProvider = Arc<dyn ModelProvider + Send + Sync>;

/// The clock the pool reads, in Unix seconds.
type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// How long an account whose sign-in failed is passed over.
const COOL_SECS: u64 = 5 * 60;

/// The file under `AURA_HOME` a machine's processes keep their
/// [`PlanBook`] in.
pub const PLAN_STATUS_FILE: &str = "plan_status.json";

/// Sends a plan's calls on the best of its linked accounts.
pub struct PlanPool {
    kind: ProviderKind,
    plan: Plan,
    inner: SharedProvider,
    resolver: Arc<dyn CredentialResolver>,
    book: Arc<PlanBook>,
    clock: Clock,
    /// The resolver's routes generation as of the last call.
    routes_seen: AtomicU64,
}

/// An account a call left, and why.
struct Left {
    id: String,
    label: String,
    reason: SwitchReason,
    window: Option<String>,
    until: Option<u64>,
}

impl Left {
    fn sign_in(account: &PlanAccount) -> Self {
        Self {
            id: account.id.clone(),
            label: account.label.clone(),
            reason: SwitchReason::SignIn,
            window: None,
            until: None,
        }
    }
}

/// What the accounts that refused a call so far told.
#[derive(Default)]
struct Refusals {
    /// The first account the call left.
    left: Option<Left>,
    /// The limit back soonest, and when.
    soonest: Option<(u64, Box<LimitReached>)>,
    /// The first refused or failed sign-in.
    sign_in: Option<ReasonerError>,
    /// The accounts at their limit, in the order they refused.
    limited: Vec<PlanAccount>,
    /// The accounts whose sign-in failed, in the order they refused.
    signed_out: Vec<PlanAccount>,
}

impl Refusals {
    /// What the call fails with when no account of `plan` took it, naming
    /// the accounts that refused it ([`name_accounts`]) so a hold can say
    /// which to sign in again or wait for.
    fn into_error(self, plan: Plan) -> ReasonerError {
        match (self.soonest, self.sign_in) {
            (Some((_, mut reached)), _) => {
                let limited: Vec<&PlanAccount> = self.limited.iter().collect();
                reached.account =
                    Some(name_accounts("", &limited)).filter(|named| !named.is_empty());
                ReasonerError::LimitReached(reached)
            }
            (None, Some(ReasonerError::Api { status, message })) => {
                let signed_out: Vec<&PlanAccount> = self.signed_out.iter().collect();
                ReasonerError::Api {
                    status,
                    message: name_accounts(&message, &signed_out),
                }
            }
            (None, Some(refused)) => refused,
            (None, None) => ReasonerError::Internal(format!("no {} account", plan.label())),
        }
    }
}

impl PlanPool {
    /// Serve the plan of `kind` (Claude or ChatGPT) with `inner`, signing
    /// each call for one of `resolver`'s accounts and keeping what their
    /// calls tell of them in `book`.
    #[must_use]
    pub fn new(
        kind: ProviderKind,
        inner: SharedProvider,
        resolver: Arc<dyn CredentialResolver>,
        book: Arc<PlanBook>,
    ) -> Self {
        let plan = match kind {
            ProviderKind::Chatgpt => Plan::Chatgpt,
            ProviderKind::Grok => Plan::Grok,
            _ => Plan::Claude,
        };
        let routes_seen = AtomicU64::new(resolver.routes_generation());
        Self {
            kind,
            plan,
            inner,
            resolver,
            book,
            clock: Arc::new(crate::limit::now_unix),
            routes_seen,
        }
    }

    /// Read the time from `clock` (Unix seconds); for tests.
    #[doc(hidden)]
    #[must_use]
    pub fn with_clock(mut self, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Send `request` with `send` on the first account, in the book's
    /// order, that takes it. Returns what it answered and the account,
    /// `None` when the resolver lists none.
    async fn run<T: Send>(
        &self,
        request: ModelRequest,
        send: Sender<T>,
    ) -> Result<(T, Option<PlanAccount>), ReasonerError> {
        let accounts = self.resolver.accounts(self.kind).await;
        if accounts.is_empty() {
            let credential = self
                .resolver
                .inference_credential(self.kind)
                .await
                .map_err(auth_to_reasoner)?;
            let out = self.send_fresh(&request, credential, send).await?;
            return Ok((out, None));
        }
        let now = (self.clock)();
        let model = request.model.to_string();
        let affinity = request.plan_affinity.clone();
        let own = affinity
            .as_deref()
            .and_then(|key| self.book.sticky(key, now));
        let mut refusals = Refusals::default();
        for account in self.book.rank(&accounts, &model, affinity.as_deref(), now) {
            let credential = match self
                .resolver
                .account_credential(self.kind, &account.id)
                .await
            {
                Ok(credential) => credential,
                Err(e) => {
                    warn!(plan = self.plan.label(), account = %account.label, error = %e, "Plan account could not sign the call; trying the next");
                    self.cool(&account, auth_to_reasoner(e), now, &mut refusals);
                    continue;
                }
            };
            // Kept to name the refused token on a 401: a newer one the
            // vault holds by then is not thrown away.
            let bearer = credential.bearer.clone();
            match self.send_fresh(&request, credential, send).await {
                Ok(out) => {
                    self.book
                        .served(&account.id, &model, affinity.as_deref(), now);
                    let left = refusals.left;
                    self.announce(own.as_deref(), left, &accounts, &account, &model, now);
                    return Ok((out, Some(account)));
                }
                Err(e) => self.refused(&account, &bearer, e, now, &mut refusals)?,
            }
        }
        Err(refusals.into_error(self.plan))
    }

    /// Note that `account` refused a call signed with `bearer` with
    /// `error`, so the call goes on to the next account; or give `error`
    /// back when it is the call's own.
    fn refused(
        &self,
        account: &PlanAccount,
        bearer: &str,
        error: ReasonerError,
        now: u64,
        refusals: &mut Refusals,
    ) -> Result<(), ReasonerError> {
        match error {
            ReasonerError::LimitReached(reached) => {
                let until = reached.back_at(now);
                info!(plan = self.plan.label(), account = %account.label, window = ?reached.window, until, "Plan account reached its limit; trying the next");
                self.book
                    .limited(&account.id, reached.window.as_deref(), until, now);
                refusals.left.get_or_insert_with(|| Left {
                    id: account.id.clone(),
                    label: account.label.clone(),
                    reason: SwitchReason::Limit,
                    window: reached.window.clone(),
                    until: Some(until),
                });
                if (refusals.soonest.as_ref()).is_none_or(|(back, _)| until < *back) {
                    refusals.soonest = Some((until, reached));
                }
                refusals.limited.push(account.clone());
                Ok(())
            }
            e @ ReasonerError::Api {
                status: 401 | 403, ..
            } => {
                warn!(plan = self.plan.label(), account = %account.label, error = %e, "Plan account's sign-in was refused; trying the next");
                if matches!(e, ReasonerError::Api { status: 401, .. }) {
                    self.resolver.refused(&account.id, bearer);
                }
                self.cool(account, e, now, refusals);
                Ok(())
            }
            other => Err(other),
        }
    }

    /// Pass `account` over for a while: its sign-in failed with `error`.
    fn cool(&self, account: &PlanAccount, error: ReasonerError, now: u64, refusals: &mut Refusals) {
        self.book.cool(&account.id, now.saturating_add(COOL_SECS));
        refusals.left.get_or_insert_with(|| Left::sign_in(account));
        refusals.sign_in.get_or_insert(error);
        refusals.signed_out.push(account.clone());
    }

    /// Tell the caller when `served` took the call from the conversation's
    /// own account `own`, or from the account it was sent to first, the
    /// one it `left`.
    fn announce(
        &self,
        own: Option<&str>,
        left: Option<Left>,
        accounts: &[PlanAccount],
        served: &PlanAccount,
        model: &str,
        now: u64,
    ) {
        let from = match own {
            Some(own) if own == served.id => return,
            Some(own) => match left.filter(|left| left.id == own) {
                Some(left) => left,
                None => {
                    let Some(account) = accounts.iter().find(|a| a.id == own) else {
                        return;
                    };
                    let (reason, window, until) = match self.book.hold(own, model, now) {
                        Some(Hold::Limit(limit)) => {
                            (SwitchReason::Limit, limit.window, Some(limit.until))
                        }
                        Some(Hold::SignIn) => (SwitchReason::SignIn, None, None),
                        Some(Hold::Near(window)) => (SwitchReason::Near, Some(window), None),
                        None => return,
                    };
                    Left {
                        id: account.id.clone(),
                        label: account.label.clone(),
                        reason,
                        window,
                        until,
                    }
                }
            },
            None => match left {
                Some(left) => left,
                None => return,
            },
        };
        let notice = PlanSwitchNotice {
            plan: self.plan,
            from: from.label,
            to: served.label.clone(),
            reason: from.reason,
            window: from.window,
            until: from.until,
        };
        info!(plan = self.plan.label(), from = %notice.from, to = %notice.to, reason = ?notice.reason, "Plan call moved to another account");
        emit_retry(RetryInfo {
            reason: REASON_SWITCH.to_string(),
            attempt: 1,
            wait_ms: 0,
            provider: self.inner.name().to_string(),
            model: model.to_string(),
            status: None,
            message: None,
            plan_fallback: None,
            plan_switch: Some(notice),
        });
    }
}

/// Name `account` on `readings` and keep them in `book`.
fn note_readings(book: &PlanBook, account: &PlanAccount, readings: &mut [PlanUsage], now: u64) {
    for reading in readings.iter_mut() {
        reading.account = Some(account.label.clone());
    }
    book.observe(&account.id, readings, now);
}

#[async_trait]
impl ModelProvider for PlanPool {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let (mut response, account) = self.run(request, send_complete).await?;
        if let Some(account) = account {
            let now = (self.clock)();
            note_readings(&self.book, &account, &mut response.trace.plan_usage, now);
        }
        Ok(response)
    }

    async fn complete_streaming(
        &self,
        request: ModelRequest,
    ) -> Result<StreamEventStream, ReasonerError> {
        let (stream, account) = self.run(request, send_streaming).await?;
        let Some(account) = account else {
            return Ok(stream);
        };
        let book = Arc::clone(&self.book);
        let clock = Arc::clone(&self.clock);
        Ok(Box::pin(stream.map(move |event| match event {
            Ok(StreamEvent::HttpMeta {
                request_id,
                mut plan_usage,
            }) => {
                note_readings(&book, &account, &mut plan_usage, clock());
                Ok(StreamEvent::HttpMeta {
                    request_id,
                    plan_usage,
                })
            }
            other => other,
        })))
    }

    /// The streaming call lifted to response events, as the providers
    /// behind a pool do it, so its usage readings are seen first.
    async fn complete_response_stream(
        &self,
        request: ModelRequest,
    ) -> Result<ResponseEventStream, ReasonerError> {
        let stream = self.complete_streaming(request).await?;
        Ok(crate::response_stream::response_stream_from_event_stream(
            stream,
        ))
    }

    async fn health_check(&self) -> bool {
        self.inner.health_check().await
    }
}

#[cfg(test)]
mod book_tests;
#[cfg(test)]
mod fresh_tests;
#[cfg(test)]
mod tests;
