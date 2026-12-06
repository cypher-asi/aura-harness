//! z-billing's JSON ([`super::wire`]) mapped to what the page shows
//! ([`BillingSnapshot`]): RFC 3339 times to Unix milliseconds, type and
//! status names to enums (unknown ones kept by name), and the credits
//! used in the current window.

use super::wire::{AccountWire, PaymentsWire, SubscriptionWire, TransactionWire, TransactionsWire};
use aura_ui::events::{
    BillingSnapshot, CreditKind, CreditTransactionView, CreditsView, PaymentView, PaymentsView,
    SubscriptionState, SubscriptionView, UsageView, UsageWindow,
};

/// The free plan's usage window: the last 30 days.
const FREE_WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// What the four reads gave, before mapping.
pub(crate) struct Reads {
    pub(crate) account: AccountWire,
    pub(crate) subscription: SubscriptionWire,
    pub(crate) transactions: TransactionsWire,
    pub(crate) payments: PaymentsView,
}

/// The page's snapshot of `reads`, usage counted back from `now_ms`.
pub(crate) fn snapshot(reads: Reads, now_ms: i64) -> BillingSnapshot {
    let subscription = subscription(&reads.subscription);
    let transactions: Vec<CreditTransactionView> = reads
        .transactions
        .transactions
        .iter()
        .map(transaction)
        .collect();
    let more = reads.transactions.has_more;
    BillingSnapshot {
        credits: credits(&reads.account),
        usage: usage(&subscription, &transactions, more, now_ms),
        subscription,
        transactions,
        transactions_more: more,
        payments: reads.payments,
    }
}

/// `text` (RFC 3339) in Unix milliseconds; `None` when it does not read.
pub(crate) fn time_ms(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.timestamp_millis())
}

/// z-billing's transaction type, written `subscriptiongrant` (its
/// `Debug` lower-cased) or `subscription_grant`.
pub(crate) fn credit_kind(name: &str) -> CreditKind {
    let squashed: String = name
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect();
    match squashed.as_str() {
        "purchase" => CreditKind::Purchase,
        "usage" => CreditKind::Usage,
        "subscriptiongrant" => CreditKind::SubscriptionGrant,
        "monthlyallowance" => CreditKind::MonthlyAllowance,
        "refund" => CreditKind::Refund,
        "bonus" => CreditKind::Bonus,
        "autorefill" => CreditKind::AutoRefill,
        "signupgrant" => CreditKind::SignupGrant,
        "dailygrant" => CreditKind::DailyGrant,
        "referralbonus" => CreditKind::ReferralBonus,
        _ => CreditKind::Other(name.to_string()),
    }
}

/// The subscription's state: z-billing's `status` when it sends one,
/// else `Active` for a subscriber (an older z-billing) and `None` for
/// the free plan.
pub(crate) fn subscription_state(
    status: Option<&str>,
    is_subscribed: bool,
) -> Option<SubscriptionState> {
    match status.map(str::trim) {
        Some("active") => Some(SubscriptionState::Active),
        Some("cancelled" | "canceled") => Some(SubscriptionState::Cancelled),
        Some("past_due") => Some(SubscriptionState::PastDue),
        Some(other) if !other.is_empty() => Some(SubscriptionState::Other(other.to_string())),
        _ => is_subscribed.then_some(SubscriptionState::Active),
    }
}

fn credits(account: &AccountWire) -> CreditsView {
    CreditsView {
        balance_cents: account.balance_cents,
        lifetime_purchased_cents: account.lifetime_purchased_cents,
        lifetime_granted_cents: account.lifetime_granted_cents,
        lifetime_used_cents: account.lifetime_used_cents,
        auto_refill: account.auto_refill_enabled,
    }
}

fn subscription(wire: &SubscriptionWire) -> SubscriptionView {
    SubscriptionView {
        plan: wire.plan.trim().to_lowercase(),
        state: subscription_state(wire.status.as_deref(), wire.is_subscribed),
        monthly_credits: wire.monthly_credits,
        monthly_price_cents: wire.monthly_price_cents,
        period_start_ms: wire.current_period_start.as_deref().and_then(time_ms),
        period_end_ms: wire.current_period_end.as_deref().and_then(time_ms),
    }
}

fn transaction(wire: &TransactionWire) -> CreditTransactionView {
    CreditTransactionView {
        id: wire.id.clone(),
        kind: credit_kind(&wire.transaction_type),
        amount_cents: wire.amount_cents,
        balance_after_cents: wire.balance_after_cents,
        description: wire.description.trim().to_string(),
        at_ms: time_ms(&wire.created_at),
    }
}

/// The payments z-billing listed.
pub(crate) fn payments(wire: &PaymentsWire) -> PaymentsView {
    PaymentsView::Listed {
        payments: wire
            .payments
            .iter()
            .map(|p| PaymentView {
                id: p.id.clone(),
                amount_cents: p.amount_cents,
                currency: p.currency.to_lowercase(),
                status: p.status.clone(),
                description: p.description.clone().filter(|d| !d.trim().is_empty()),
                at_ms: time_ms(&p.created_at),
            })
            .collect(),
        more: wire.has_more,
    }
}

/// Credits used in the window: the subscription's period when it has a
/// start, else the last 30 days. `None` when the loaded history (newest
/// first) may not reach back to the window's start, so the sum would
/// come out short.
pub(crate) fn usage(
    subscription: &SubscriptionView,
    transactions: &[CreditTransactionView],
    more: bool,
    now_ms: i64,
) -> Option<UsageView> {
    let (since_ms, window) = match subscription.period_start_ms {
        Some(start) if subscription.is_subscribed() => (start, UsageWindow::Period),
        _ => (now_ms - FREE_WINDOW_MS, UsageWindow::Last30Days),
    };
    let oldest = transactions.iter().rev().find_map(|t| t.at_ms);
    let reaches_back = !more || oldest.is_some_and(|at| at < since_ms);
    if !reaches_back {
        return None;
    }
    let used_cents = transactions
        .iter()
        .filter(|t| t.kind == CreditKind::Usage && t.at_ms.is_some_and(|at| at >= since_ms))
        .map(|t| -t.amount_cents)
        .sum::<i64>()
        .max(0);
    Some(UsageView {
        since_ms,
        used_cents,
        window,
    })
}
