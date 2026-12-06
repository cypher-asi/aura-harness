//! Stripe subscription and invoice events.

use crate::error::ApiError;
use crate::state::AppState;
use z_billing_core::{CreditTransaction, Plan, Subscription, SubscriptionStatus};

use super::{
    extract_user_id, plan_from_invoice_lines, plan_from_stripe_price_id, sync_pro_status_to_zos,
};

/// Handle Stripe subscription created or updated.
///
/// Updates the z-billing Account to mirror Stripe subscription state.
/// Handles new subscriptions, plan changes, cancellation pending, and status changes.
#[allow(
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "one Stripe event's effects, in order; inviter and invitee are the referral's names"
)]
pub(super) async fn handle_subscription_update(
    state: &AppState,
    data: &serde_json::Value,
    event_type: &str,
) -> Result<(), ApiError> {
    let subscription_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
    let status = data
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let cancel_at_period_end = data
        .get("cancel_at_period_end")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    let Some(user_id) = extract_user_id(data, state) else {
        tracing::warn!(subscription_id = %subscription_id, "Subscription update — no user_id in metadata or customer lookup, skipping");
        return Ok(());
    };

    // Resolve plan from price ID
    let price_id = data
        .get("items")
        .and_then(|i| i.get("data"))
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|item| item.get("price"))
        .and_then(|p| p.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let plan = plan_from_stripe_price_id(price_id);

    // Parse billing period
    let period_start = data
        .get("current_period_start")
        .and_then(serde_json::Value::as_i64)
        .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
        .unwrap_or_else(chrono::Utc::now);
    let period_end = data
        .get("current_period_end")
        .and_then(serde_json::Value::as_i64)
        .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
        .unwrap_or_else(chrono::Utc::now);

    // Map Stripe status
    let sub_status = if cancel_at_period_end {
        SubscriptionStatus::Cancelled
    } else {
        match status {
            "active" | "trialing" => SubscriptionStatus::Active,
            "past_due" => SubscriptionStatus::PastDue,
            _ => SubscriptionStatus::Cancelled,
        }
    };

    // Update account
    let mut account = if let Some(a) = state.store.get_account(&user_id)? {
        a
    } else {
        let a = z_billing_core::Account::new(user_id);
        state.store.put_account(&a)?;
        a
    };

    if let Some(cid) = data.get("customer").and_then(|v| v.as_str()) {
        account.stripe_customer_id = Some(cid.to_string());
    }

    account.subscription = Some(Subscription {
        plan: plan.clone(),
        status: sub_status,
        current_period_start: period_start,
        current_period_end: period_end,
        lago_subscription_id: String::new(),
        stripe_subscription_id: Some(subscription_id.to_string()),
        created_at: account
            .subscription
            .as_ref()
            .map_or_else(chrono::Utc::now, |s| s.created_at),
    });
    account.updated_at = chrono::Utc::now();
    state.store.put_account(&account)?;

    // Grant referral credits on first subscription if this user was referred.
    // Only fires once — checked via ReferralBonus transaction history.
    if let Some(ref inviter_id_str) = account.referred_by {
        if let Ok(inviter_id) = inviter_id_str.parse::<z_billing_core::UserId>() {
            // Check if referral already granted
            let already_granted = state.store.has_referral_bonus(&user_id)?;

            if !already_granted {
                let amount = crate::handlers::credits::referral_grant_amount();

                // Grant to invitee
                let invitee_balance = {
                    let acc = state
                        .store
                        .get_account(&user_id)?
                        .unwrap_or(account.clone());
                    let nb = acc.balance_cents + amount;
                    let tx = CreditTransaction::referral_bonus(
                        user_id,
                        amount,
                        nb,
                        format!("Referral bonus — invited by {inviter_id_str}"),
                    );
                    state.store.add_credits(&user_id, amount, &tx)?
                };

                // Grant to inviter
                let inviter_balance = {
                    let acc = if let Some(a) = state.store.get_account(&inviter_id)? {
                        a
                    } else {
                        let a = z_billing_core::Account::new(inviter_id);
                        state.store.put_account(&a)?;
                        a
                    };
                    let nb = acc.balance_cents + amount;
                    let tx = CreditTransaction::referral_bonus(
                        inviter_id,
                        amount,
                        nb,
                        format!("Referral bonus — {user_id} subscribed"),
                    );
                    state.store.add_credits(&inviter_id, amount, &tx)?
                };

                tracing::info!(
                    user_id = %user_id,
                    inviter_id = %inviter_id_str,
                    amount = %amount,
                    "Referral credits granted on first subscription"
                );

                // Broadcast balance updates
                #[allow(clippy::cast_precision_loss)]
                let _ = state.balance_tx.send(
                    serde_json::json!({
                        "type": "balance.updated",
                        "userId": user_id.to_string(),
                        "balanceCents": invitee_balance,
                    })
                    .to_string(),
                );
                let _ = state.balance_tx.send(
                    serde_json::json!({
                        "type": "balance.updated",
                        "userId": inviter_id_str,
                        "balanceCents": inviter_balance,
                    })
                    .to_string(),
                );
            }
        }
    }

    tracing::info!(
        user_id = %user_id,
        subscription_id = %subscription_id,
        plan = ?plan,
        status = %status,
        cancel_at_period_end = %cancel_at_period_end,
        "Subscription synced to z-billing"
    );

    if event_type == "customer.subscription.created" {
        crate::mixpanel::track(
            state.config.mixpanel_token.as_deref(),
            "subscription_created",
            &user_id.to_string(),
            serde_json::json!({
                "plan": format!("{plan:?}"),
                "subscription_id": subscription_id,
            }),
        );
    }

    // Sync pro status to zos-api (any paid tier = pro).
    // cancel_at_period_end means user still has access until period ends,
    // so they remain pro. Only handle_subscription_deleted revokes pro.
    let is_pro = plan != Plan::Mortal;
    sync_pro_status_to_zos(state, &user_id, is_pro);

    Ok(())
}

/// Handle Stripe subscription deleted (fully ended).
///
/// Reverts the account to Mortal tier.
pub(super) async fn handle_subscription_deleted(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let subscription_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");

    let Some(user_id) = extract_user_id(data, state) else {
        tracing::warn!(subscription_id = %subscription_id, "Subscription deleted — no user_id, skipping");
        return Ok(());
    };

    if let Some(mut account) = state.store.get_account(&user_id)? {
        account.subscription = None;
        account.updated_at = chrono::Utc::now();
        state.store.put_account(&account)?;

        tracing::info!(user_id = %user_id, subscription_id = %subscription_id, "Subscription ended — reverted to Mortal");

        crate::mixpanel::track(
            state.config.mixpanel_token.as_deref(),
            "subscription_cancelled",
            &user_id.to_string(),
            serde_json::json!({}),
        );

        // Sync pro status to zos-api (no subscription = not pro)
        sync_pro_status_to_zos(state, &user_id, false);
    }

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
/// allowance prorated, which is only correct when no prior allowance has been
/// granted this cycle (e.g. fresh subscription created mid-cycle, if that ever
/// happens — current flow grants full month for create/cycle billing reasons).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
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

/// Handle invoice.paid — grant monthly credits on subscription renewal.
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
pub(super) async fn handle_invoice_paid(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    // Only process subscription invoices
    let Some(subscription_id) = data.get("subscription").and_then(|v| v.as_str()) else {
        return Ok(());
    };

    let Some(user_id) = extract_user_id(data, state) else {
        tracing::warn!(subscription_id = %subscription_id, "invoice.paid — no user_id, skipping credit grant");
        return Ok(());
    };

    let Some(account) = state.store.get_account(&user_id)? else {
        tracing::warn!(user_id = %user_id, "invoice.paid — account not found");
        return Ok(());
    };

    // Resolve the active plan from the invoice's line items. Reading from the
    // invoice (rather than account.subscription) keeps this handler correct
    // even if customer.subscription.updated has not yet been persisted for the
    // same billing event.
    let Some(plan) = plan_from_invoice_lines(data) else {
        tracing::warn!(
            user_id = %user_id,
            subscription_id = %subscription_id,
            "invoice.paid — no resolvable plan from invoice line items, skipping",
        );
        return Ok(());
    };
    let plan_credits = plan.monthly_credits();
    if plan_credits <= 0 {
        return Ok(());
    }

    let billing_reason = data
        .get("billing_reason")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let invoice_amount_cents = data
        .get("amount_paid")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);

    // Determine credits to grant based on the kind of billing event.
    // - subscription_update (mid-cycle plan change): grant proportional to
    //   the fraction of the cycle remaining, mirroring Stripe's money proration.
    // - subscription_create / subscription_cycle: grant the full monthly
    //   allowance for the new period.
    // - anything else (manual, threshold, etc.): skip.
    let (credits, grant_kind) = match billing_reason {
        "subscription_update" => {
            if invoice_amount_cents <= 0 {
                tracing::info!(
                    user_id = %user_id,
                    subscription_id = %subscription_id,
                    billing_reason = %billing_reason,
                    "invoice.paid — non-positive amount on plan change, skipping grant",
                );
                return Ok(());
            }
            let Some(sub) = account.subscription.as_ref() else {
                tracing::warn!(
                    user_id = %user_id,
                    subscription_id = %subscription_id,
                    "invoice.paid — subscription_update without an account subscription, skipping",
                );
                return Ok(());
            };
            let now = chrono::Utc::now();
            let cycle_seconds = (sub.current_period_end - sub.current_period_start).num_seconds();
            let remaining_seconds = (sub.current_period_end - now).num_seconds();
            let already_granted = state
                .store
                .sum_monthly_allowance_since(&user_id, sub.current_period_start)?;
            let c = prorated_upgrade_credits(
                plan_credits,
                already_granted,
                cycle_seconds,
                remaining_seconds,
            );
            (c, "prorated")
        }
        "subscription_create" | "subscription_cycle" => (plan_credits, "full"),
        other => {
            tracing::info!(
                user_id = %user_id,
                subscription_id = %subscription_id,
                billing_reason = %other,
                "invoice.paid — non-subscription billing_reason, skipping credit grant",
            );
            return Ok(());
        }
    };

    if credits <= 0 {
        tracing::info!(
            user_id = %user_id,
            plan = ?plan,
            plan_credits = %plan_credits,
            billing_reason = %billing_reason,
            grant_kind = %grant_kind,
            subscription_id = %subscription_id,
            "invoice.paid — no credits to grant",
        );
        return Ok(());
    }

    let new_balance = account.balance_cents + credits;
    let tx = CreditTransaction::monthly_allowance(user_id, credits, new_balance);
    let balance = state.store.add_credits(&user_id, credits, &tx)?;

    // Advance the monthly clock only on full-grant events (renewal / create).
    // For prorated mid-cycle grants we leave last_monthly_grant_at unchanged
    // so the lazy try_monthly_allowance check still fires at the right time
    // if a later invoice.paid is dropped.
    if grant_kind == "full" {
        let mut updated = state
            .store
            .get_account(&user_id)?
            .unwrap_or_else(|| account.clone());
        updated.last_monthly_grant_at = Some(chrono::Utc::now());
        updated.updated_at = chrono::Utc::now();
        state.store.put_account(&updated)?;
    }

    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    tracing::info!(
        user_id = %user_id,
        plan = ?plan,
        credits_granted = %credits,
        balance = %balance,
        billing_reason = %billing_reason,
        grant_kind = %grant_kind,
        subscription_id = %subscription_id,
        "invoice.paid — credits granted",
    );

    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "subscription_payment_received",
        &user_id.to_string(),
        serde_json::json!({
            "plan": format!("{plan:?}"),
            "amount_cents": invoice_amount_cents,
            "amount_dollars": invoice_amount_cents as f64 / 100.0,
            "credits_granted": credits,
            "balance_after": balance,
            "billing_reason": billing_reason,
            "grant_kind": grant_kind,
        }),
    );

    Ok(())
}

/// Handle invoice payment failure — mark subscription as `past_due`.
pub(super) async fn handle_payment_failed(
    state: &AppState,
    data: &serde_json::Value,
) -> Result<(), ApiError> {
    let invoice_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");

    if let Some(user_id) = extract_user_id(data, state) {
        if let Some(mut account) = state.store.get_account(&user_id)? {
            if let Some(ref mut sub) = account.subscription {
                sub.status = SubscriptionStatus::PastDue;
                account.updated_at = chrono::Utc::now();
                state.store.put_account(&account)?;

                tracing::warn!(user_id = %user_id, invoice_id = %invoice_id, "Payment failed — subscription past_due");

                crate::mixpanel::track(
                    state.config.mixpanel_token.as_deref(),
                    "payment_failed",
                    &user_id.to_string(),
                    serde_json::json!({}),
                );

                return Ok(());
            }
        }
    }

    tracing::warn!(invoice_id = %invoice_id, "Payment failed — could not resolve user");
    Ok(())
}
