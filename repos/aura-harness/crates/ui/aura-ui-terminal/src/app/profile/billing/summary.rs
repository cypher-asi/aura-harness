//! The session's [`BillingSnapshot`] as the page's texts
//! ([`BillingSummary`]): credits with thousands separators and their
//! dollars beside them (one credit is one cent), dates as `Jun 15, 2025`,
//! plan names as z-billing's tiers read, and a tone for each state.

use crate::components::billing::{
    BillingSummary, Fact, HistoryRow, PaymentRow, PaymentsBody, PlanActions, PlanCard, Tone,
};
use crate::events::{
    BillingSnapshot, CreditKind, CreditTransactionView, PaymentView, PaymentsView,
    SubscriptionState, SubscriptionView, UsageView, UsageWindow,
};

/// What a date reads when z-billing's time did not.
const NO_DATE: &str = "—";

/// The page's texts for `snapshot`.
pub(crate) fn summary(snapshot: &BillingSnapshot) -> BillingSummary {
    let history_more = snapshot.transactions_more.then(|| {
        format!(
            "The latest {} shown; older activity is not.",
            snapshot.transactions.len()
        )
    });
    BillingSummary {
        credits: credits(snapshot),
        plan: plan(&snapshot.subscription),
        history: snapshot.transactions.iter().map(history_row).collect(),
        history_more,
        payments: payments(&snapshot.payments),
    }
}

/// `n` with a comma every three digits, and a real minus sign.
pub(crate) fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if n < 0 {
        format!("−{out}")
    } else {
        out
    }
}

/// `n` credits: `12,345 credits`, `1 credit`.
pub(crate) fn credits_text(n: i64) -> String {
    let unit = if n.abs() == 1 { "credit" } else { "credits" };
    format!("{} {unit}", grouped(n))
}

/// `cents` as dollars: `$1,234.56`, `−$0.50`.
pub(crate) fn dollars(cents: i64) -> String {
    let whole = grouped(cents.abs() / 100);
    let sign = if cents < 0 { "−" } else { "" };
    format!("{sign}${whole}.{:02}", cents.abs() % 100)
}

/// `ms` (Unix milliseconds) as `Jun 15, 2025`.
pub(crate) fn day(ms: Option<i64>) -> String {
    ms.and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(
            || NO_DATE.to_string(),
            |at| at.format("%b %-d, %Y").to_string(),
        )
}

/// z-billing's plan id as its name.
pub(crate) fn plan_name(plan: &str) -> String {
    match plan {
        "mortal" | "free" | "" => "Mortal (free)".to_string(),
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

fn credits(snapshot: &BillingSnapshot) -> Vec<Fact> {
    let c = &snapshot.credits;
    let balance_tone = if c.balance_cents <= 0 {
        Tone::Error
    } else {
        Tone::Plain
    };
    let mut facts = vec![Fact::new("Balance", credits_text(c.balance_cents))
        .detail(dollars(c.balance_cents))
        .tone(balance_tone)];
    facts.extend(snapshot.usage.map(usage_fact));
    facts.extend([
        total("Used, all time", c.lifetime_used_cents),
        total("Granted, all time", c.lifetime_granted_cents),
        total("Bought, all time", c.lifetime_purchased_cents),
        if c.auto_refill {
            Fact::new("Auto-refill", "on").tone(Tone::Success)
        } else {
            Fact::new("Auto-refill", "off").tone(Tone::Muted)
        },
    ]);
    facts
}

fn total(label: &str, cents: i64) -> Fact {
    Fact::new(label, credits_text(cents)).detail(dollars(cents))
}

fn usage_fact(usage: UsageView) -> Fact {
    let label = match usage.window {
        UsageWindow::Period => "Used this period",
        UsageWindow::Last30Days => "Used, last 30 days",
    };
    Fact::new(label, credits_text(usage.used_cents)).detail(format!(
        "{} since {}",
        dollars(usage.used_cents),
        day(Some(usage.since_ms))
    ))
}

fn plan(sub: &SubscriptionView) -> PlanCard {
    let state = sub.state.as_ref().map(|state| match state {
        SubscriptionState::Active => ("active".to_string(), Tone::Success),
        SubscriptionState::Cancelled => ("cancelled".to_string(), Tone::Warning),
        SubscriptionState::PastDue => ("past due".to_string(), Tone::Error),
        SubscriptionState::Other(name) => (name.replace('_', " "), Tone::Muted),
    });
    let monthly = Fact::new("Monthly credits", credits_text(sub.monthly_credits));
    if !sub.is_subscribed() {
        return PlanCard {
            name: plan_name(&sub.plan),
            state,
            facts: Vec::new(),
            note: Some(format!(
                "No subscription: free plan, {} each month.",
                credits_text(sub.monthly_credits)
            )),
            actions: PlanActions::default(),
        };
    }
    let mut facts = Vec::new();
    if sub.period_start_ms.is_some() || sub.period_end_ms.is_some() {
        facts.push(Fact::new(
            "Period",
            format!("{} – {}", day(sub.period_start_ms), day(sub.period_end_ms)),
        ));
    }
    if sub.period_end_ms.is_some() {
        let label = match sub.state {
            Some(SubscriptionState::Cancelled) => "Ends",
            _ => "Renews",
        };
        facts.push(Fact::new(label, day(sub.period_end_ms)));
    }
    facts.push(monthly);
    if let Some(price) = sub.monthly_price_cents {
        facts.push(Fact::new("Price", format!("{} a month", dollars(price))));
    }
    PlanCard {
        name: plan_name(&sub.plan),
        state,
        facts,
        note: None,
        actions: PlanActions::default(),
    }
}

/// A kind's short word, as History shows it.
pub(crate) fn kind_word(kind: &CreditKind) -> String {
    match kind {
        CreditKind::Purchase => "bought",
        CreditKind::Usage => "usage",
        CreditKind::SubscriptionGrant => "plan grant",
        CreditKind::MonthlyAllowance => "allowance",
        CreditKind::Refund => "refund",
        CreditKind::Bonus => "bonus",
        CreditKind::AutoRefill => "auto-refill",
        CreditKind::SignupGrant => "sign-up",
        CreditKind::DailyGrant => "daily grant",
        CreditKind::ReferralBonus => "referral",
        CreditKind::Other(name) => return name.replace('_', " "),
    }
    .to_string()
}

fn history_row(tx: &CreditTransactionView) -> HistoryRow {
    let amount = if tx.amount_cents > 0 {
        format!("+{}", grouped(tx.amount_cents))
    } else {
        grouped(tx.amount_cents)
    };
    let description = if tx.description.is_empty() {
        kind_word(&tx.kind)
    } else {
        tx.description.clone()
    };
    HistoryRow {
        date: day(tx.at_ms),
        kind: kind_word(&tx.kind),
        description,
        amount,
        credit: tx.amount_cents > 0,
        balance: grouped(tx.balance_after_cents),
    }
}

fn payments(view: &PaymentsView) -> PaymentsBody {
    match view {
        PaymentsView::Listed { payments, .. } => {
            PaymentsBody::Listed(payments.iter().map(payment_row).collect())
        }
        PaymentsView::Unavailable(why) => PaymentsBody::Unavailable(why.clone()),
    }
}

/// A payment's amount: dollars for `usd`, else the number and the code.
fn money(cents: i64, currency: &str) -> String {
    if currency.is_empty() || currency == "usd" {
        return dollars(cents);
    }
    let shown = dollars(cents).replacen('$', "", 1);
    format!("{shown} {}", currency.to_uppercase())
}

/// Stripe's status as a word and a tone.
pub(crate) fn payment_status(status: &str) -> (String, Tone) {
    match status {
        "succeeded" => ("paid".to_string(), Tone::Success),
        "processing" => ("processing".to_string(), Tone::Muted),
        "canceled" | "cancelled" => ("cancelled".to_string(), Tone::Muted),
        s if s.starts_with("requires") => ("not paid".to_string(), Tone::Warning),
        other => (other.replace('_', " "), Tone::Muted),
    }
}

fn payment_row(payment: &PaymentView) -> PaymentRow {
    let (status, status_tone) = payment_status(&payment.status);
    PaymentRow {
        date: day(payment.at_ms),
        amount: money(payment.amount_cents, &payment.currency),
        status,
        status_tone,
        description: payment
            .description
            .clone()
            .unwrap_or_else(|| "Card payment".to_string()),
    }
}
