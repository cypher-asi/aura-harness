//! Auto-refill claims in memory, under the store's one lock.

use chrono::{DateTime, Utc};
use z_billing_core::UserId;

use super::{apply_credit, not_found, Tables};
use crate::error::Result;
use crate::guard::CreditRequest;
use crate::refill::{RefillClaim, RefillOutcome};

/// Claim `user_id`'s refill at `now` when one is due.
pub(super) fn claim(
    tables: &mut Tables,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<Option<RefillClaim>> {
    let account = tables
        .accounts
        .get(user_id)
        .ok_or_else(|| not_found(user_id))?;
    let state = tables.refills.entry(*user_id).or_default();
    let Some(claim) = RefillClaim::due(account, state, now) else {
        return Ok(None);
    };
    state.claimed_at = Some(now);
    state.amount_cents = Some(claim.amount_cents);
    Ok(Some(claim))
}

/// Finish `claim` with `outcome`; the new balance when it was credited.
pub(super) fn finish(
    tables: &mut Tables,
    claim: &RefillClaim,
    outcome: &RefillOutcome,
) -> Result<Option<i64>> {
    outcome.check_against(claim)?;
    tables.account_mut(&claim.user_id)?;
    let state = tables.refills.entry(claim.user_id).or_default();
    if state.seq != claim.seq {
        return Ok(None);
    }
    state.claimed_at = None;
    if outcome.advances() {
        state.seq += 1;
        state.amount_cents = None;
    }
    let RefillOutcome::Paid(tx) = outcome else {
        return Ok(None);
    };
    let account = tables.account_mut(&claim.user_id)?;
    apply_credit(account, &CreditRequest::always(tx.clone()));
    let balance = account.balance_cents;
    let mut row = tx.clone();
    row.balance_after_cents = balance;
    tables.transactions.push(row);
    Ok(Some(balance))
}
