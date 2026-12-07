//! Stripe subscription and invoice events.

use chrono::{DateTime, Utc};
use z_billing_core::{Account, CreditTransaction, Plan, Subscription, SubscriptionStatus, UserId};
use z_billing_store::{CreditGuard, CreditRequest, StoreError};

use super::{
    extract_user_id, plan_from_invoice_lines, plan_from_stripe_price_id, str_field,
    sync_pro_status_to_zos,
};
use crate::error::ApiError;
use crate::handlers::credits::grant_referral;
use crate::state::AppState;

/// A Unix-seconds field of a Stripe object, else now.
fn time_field(data: &serde_json::Value, name: &str) -> DateTime<Utc> {
    data.get(name)
        .and_then(serde_json::Value::as_i64)
        .and_then(|ts| DateTime::from_timestamp(ts, 0))
        .unwrap_or_else(Utc::now)
}

/// The subscription a `customer.subscription.*` object describes.
fn subscription_from_stripe(
    data: &serde_json::Value,
    existing: Option<&Subscription>,
) -> Subscription {
    let price_id = data
        .get("items")
        .and_then(|i| i.get("data"))
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("price"))
        .and_then(|p| str_field(p, "id"))
        .unwrap_or("");
    let cancel_at_period_end = data
        .get("cancel_at_period_end")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let status = match str_field(data, "status") {
        _ if cancel_at_period_end => SubscriptionStatus::Cancelled,
        Some("active" | "trialing") => SubscriptionStatus::Active,
        Some("past_due") => SubscriptionStatus::PastDue,
        _ => SubscriptionStatus::Cancelled,
    };
    Subscription {
        plan: plan_from_stripe_price_id(price_id),
        status,
        current_period_start: time_field(data, "current_period_start"),
        current_period_end: time_field(data, "current_period_end"),
        lago_subscription_id: String::new(),
        stripe_subscription_id: str_field(data, "id").map(str::to_string),
        created_at: existing.map_or_else(Utc::now, |s| s.created_at),
    }
}

/// Handle Stripe subscription created or updated.
///
/// Updates the account to mirror Stripe's subscription state: new
/// subscriptions, plan changes, pending cancellation and status changes.
/// The first subscription of a referred user pays the referral bonus.
pub(super) async fn handle_subscription_update(
    state: &AppState,
    data: &serde_json::Value,
    event_type: &str,
) -> Result<(), ApiError> {
    let subscription_id = str_field(data, "id").unwrap_or("unknown");
    let Some(user_id) = extract_user_id(data, state).await? else {
        tracing::warn!(subscription_id = %subscription_id, "Subscription update — no user_id in metadata or customer lookup, skipping");
        return Ok(());
    };
    state.store.get_or_create_account(&user_id).await?;
    // Computed under the row lock from the subscription as it is now.
    let sync = |a: &mut Account| {
        if let Some(cid) = str_field(data, "customer") {
            a.stripe_customer_id = Some(cid.to_string());
        }
        a.subscription = Some(subscription_from_stripe(data, a.subscription.as_ref()));
    };
    let account = state.store.edit_account(&user_id, &sync).await?;
    let plan = account
        .subscription
        .as_ref()
        .map_or(Plan::Mortal, |s| s.plan.clone());

    grant_subscription_referral(state, &account).await?;
    tracing::info!(user_id = %user_id, subscription_id = %subscription_id, plan = ?plan, status = ?str_field(data, "status"), "Subscription synced to z-billing");
    if event_type == "customer.subscription.created" {
        crate::mixpanel::track(
            state.config.mixpanel_token.as_deref(),
            "subscription_created",
            &user_id.to_string(),
            serde_json::json!({ "plan": format!("{plan:?}"), "subscription_id": subscription_id }),
        );
    }
    // Any paid tier is pro. A pending cancellation keeps access until the
    // period ends; only handle_subscription_deleted revokes it.
    sync_pro_status_to_zos(state, &user_id, plan != Plan::Mortal);
    Ok(())
}

/// Pay the referral bonus when a referred user subscribes. The store's
/// `ReferralOnce` guard makes it once per invitee, however many
/// subscription events arrive.
async fn grant_subscription_referral(state: &AppState, account: &Account) -> Result<(), ApiError> {
    let Some(inviter_id) = account
        .referred_by
        .as_deref()
        .and_then(|s| s.parse::<UserId>().ok())
    else {
        return Ok(());
    };
    if inviter_id == account.user_id {
        return Ok(());
    }
    let description = format!("Referral bonus — {} subscribed", account.user_id);
    if grant_referral(state, &account.user_id, &inviter_id, description)
        .await?
        .is_some()
    {
        tracing::info!(user_id = %account.user_id, inviter_id = %inviter_id, "Referral credits granted on first subscription");
    }
    Ok(())
}

/// Handle Stripe subscription deleted (fully ended): back to Mortal.
pub(super) async fn handle_subscription_deleted(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let subscription_id = str_field(data, "id").unwrap_or("unknown");
    let Some(user_id) = extract_user_id(data, state).await? else {
        tracing::warn!(subscription_id = %subscription_id, "Subscription deleted — no user_id, skipping");
        return Ok(());
    };
    match state
        .store
        .edit_account(&user_id, &|a| a.subscription = None)
        .await
    {
        Ok(_) => {}
        Err(StoreError::NotFound { .. }) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    tracing::info!(user_id = %user_id, subscription_id = %subscription_id, "Subscription ended — reverted to Mortal");
    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "subscription_cancelled",
        &user_id.to_string(),
        serde_json::json!({}),
    );
    sync_pro_status_to_zos(state, &user_id, false);
    Ok(())
}

/// Compute the credit grant for a mid-cycle plan change, prorated by the
/// fraction of the billing cycle remaining.
///
/// Mirrors Stripe's money-side proration: when a subscription is updated mid-cycle
/// Stripe charges only the price *differential* for the remaining time. We grant
/// credits the same way — `(new_plan_credits - already_granted_this_cycle)` ×
/// the fraction of the cycle remaining — so credits issued track money charged.
///
/// `already_granted` is the sum of `monthly_allowance` transactions already
/// issued in the current billing period. Passing 0 yields the full new-tier
/// allowance prorated.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "credit counts stay far below 2^52; the ratio is clamped to [0, 1]"
)]
pub(super) fn prorated_upgrade_credits(
    plan_credits: i64,
    already_granted: i64,
    cycle_seconds: i64,
    remaining_seconds: i64,
) -> i64 {
    if cycle_seconds <= 0 {
        return 0;
    }
    let diff = (plan_credits - already_granted).max(0);
    if diff == 0 {
        return 0;
    }
    let remaining = remaining_seconds.max(0);
    let ratio = (remaining as f64 / cycle_seconds as f64).clamp(0.0, 1.0);
    (diff as f64 * ratio).round() as i64
}

/// How an `invoice.paid` grants credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrantKind {
    /// A new period: the full allowance, and the monthly clock moves.
    Full,
    /// A mid-cycle upgrade: the prorated difference; the clock stays.
    Prorated,
}

impl GrantKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Prorated => "prorated",
        }
    }
}

/// What a paid invoice grants.
struct InvoiceGrant {
    plan: Plan,
    credits: i64,
    kind: GrantKind,
    billing_reason: String,
    amount_paid_cents: i64,
}

/// Handle `invoice.paid`: grant the monthly credits a subscription invoice
/// pays for. The webhook claim makes a redelivery a no-op.
pub(super) async fn handle_invoice_paid(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let Some(subscription_id) = str_field(data, "subscription") else {
        return Ok(());
    };
    let Some(user_id) = extract_user_id(data, state).await? else {
        tracing::warn!(subscription_id = %subscription_id, "invoice.paid — no user_id, skipping credit grant");
        return Ok(());
    };
    let Some(account) = state.store.get_account(&user_id).await? else {
        tracing::warn!(user_id = %user_id, "invoice.paid — account not found");
        return Ok(());
    };
    let Some(grant) = invoice_grant(state, data, &account).await? else {
        return Ok(());
    };
    let tx = CreditTransaction::monthly_allowance(user_id, grant.credits, 0);
    // Only a full grant moves the monthly clock: after a prorated one the
    // lazy backstop must still fire on time if a later invoice is dropped.
    let guard = match grant.kind {
        GrantKind::Full => CreditGuard::MonthlyRenewal,
        GrantKind::Prorated => CreditGuard::Always,
    };
    let balance = state
        .store
        .credit(&CreditRequest::guarded(tx, guard))
        .await?
        .ok_or_else(|| ApiError::Internal("an unguarded invoice grant was refused".into()))?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(user_id = %user_id, plan = ?grant.plan, credits_granted = %grant.credits, balance = %balance, billing_reason = %grant.billing_reason, grant_kind = %grant.kind.as_str(), subscription_id = %subscription_id, "invoice.paid — credits granted");
    track_invoice_paid(state, &user_id, &grant, balance);
    Ok(())
}

/// What `invoice.paid` should grant, or `None` (logged) when nothing.
async fn invoice_grant(
    state: &AppState,
    data: &serde_json::Value,
    account: &Account,
) -> Result<Option<InvoiceGrant>, ApiError> {
    // The invoice's own line items, not account.subscription, so this holds
    // even before customer.subscription.updated is stored.
    let Some(plan) = plan_from_invoice_lines(data) else {
        tracing::warn!(user_id = %account.user_id, "invoice.paid — no resolvable plan from invoice line items, skipping");
        return Ok(None);
    };
    let plan_credits = plan.monthly_credits();
    let billing_reason = str_field(data, "billing_reason").unwrap_or("").to_string();
    let amount_paid_cents = data
        .get("amount_paid")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let (credits, kind) = match billing_reason.as_str() {
        "subscription_create" | "subscription_cycle" => (plan_credits, GrantKind::Full),
        "subscription_update" if amount_paid_cents > 0 => {
            let credits = prorated_credits(state, account, plan_credits).await?;
            (credits, GrantKind::Prorated)
        }
        _ => (0, GrantKind::Full),
    };
    if credits <= 0 {
        tracing::info!(user_id = %account.user_id, plan = ?plan, billing_reason = %billing_reason, amount_paid_cents = %amount_paid_cents, "invoice.paid — no credits to grant");
        return Ok(None);
    }
    Ok(Some(InvoiceGrant {
        plan,
        credits,
        kind,
        billing_reason,
        amount_paid_cents,
    }))
}

/// The prorated credits of a mid-cycle upgrade to a plan of
/// `plan_credits`, given what this period already got.
async fn prorated_credits(
    state: &AppState,
    account: &Account,
    plan_credits: i64,
) -> Result<i64, ApiError> {
    let Some(sub) = account.subscription.as_ref() else {
        tracing::warn!(user_id = %account.user_id, "invoice.paid — subscription_update without an account subscription, skipping");
        return Ok(0);
    };
    let cycle_seconds = (sub.current_period_end - sub.current_period_start).num_seconds();
    let remaining_seconds = (sub.current_period_end - Utc::now()).num_seconds();
    let already_granted = state
        .store
        .sum_monthly_allowance_since(&account.user_id, sub.current_period_start)
        .await?;
    Ok(prorated_upgrade_credits(
        plan_credits,
        already_granted,
        cycle_seconds,
        remaining_seconds,
    ))
}

#[allow(
    clippy::cast_precision_loss,
    reason = "analytics value; cents stay far below 2^52"
)]
fn track_invoice_paid(state: &AppState, user_id: &UserId, grant: &InvoiceGrant, balance: i64) {
    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "subscription_payment_received",
        &user_id.to_string(),
        serde_json::json!({
            "plan": format!("{:?}", grant.plan),
            "amount_cents": grant.amount_paid_cents,
            "amount_dollars": grant.amount_paid_cents as f64 / 100.0,
            "credits_granted": grant.credits,
            "balance_after": balance,
            "billing_reason": grant.billing_reason,
            "grant_kind": grant.kind.as_str(),
        }),
    );
}

/// Handle invoice payment failure — mark the subscription as `past_due`.
pub(super) async fn handle_payment_failed(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let invoice_id = str_field(data, "id").unwrap_or("unknown");
    let account = match extract_user_id(data, state).await? {
        Some(user_id) => mark_past_due(state, &user_id).await?,
        None => None,
    };
    let Some(account) = account else {
        tracing::warn!(invoice_id = %invoice_id, "Payment failed — could not resolve user");
        return Ok(());
    };
    tracing::warn!(user_id = %account.user_id, invoice_id = %invoice_id, "Payment failed — subscription past_due");
    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "payment_failed",
        &account.user_id.to_string(),
        serde_json::json!({}),
    );
    Ok(())
}

/// Mark the user's subscription `past_due`; the account, when it has a
/// subscription.
async fn mark_past_due(state: &AppState, user_id: &UserId) -> Result<Option<Account>, ApiError> {
    let mark = |a: &mut Account| {
        if let Some(sub) = a.subscription.as_mut() {
            sub.status = SubscriptionStatus::PastDue;
        }
    };
    match state.store.edit_account(user_id, &mark).await {
        Ok(account) => Ok(account.subscription.is_some().then_some(account)),
        Err(StoreError::NotFound { .. }) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
