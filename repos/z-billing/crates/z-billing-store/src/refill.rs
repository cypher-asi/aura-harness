//! Auto-refill claims: the rules that make a refill charge the card at
//! most once, however many instances see the low balance.
//!
//! An account numbers its refills (`seq`). A refill is claimed under the
//! account's lock ([`crate::Store::claim_auto_refill`]); the claim carries
//! the Stripe idempotency key of its number, so every attempt at the same
//! refill, from any instance, is the same request to Stripe. Finishing it
//! ([`crate::Store::finish_auto_refill`]) credits a paid refill once and
//! moves to the next number, except when the outcome is unknown: then the
//! number, its key and its amount are kept, so the next attempt asks
//! Stripe the same question and gets the first answer back.
//!
//! Every store implementation uses [`RefillClaim::due`], so they agree on
//! when a refill is due.

use chrono::{DateTime, TimeDelta, Utc};
use z_billing_core::{Account, CreditTransaction, UserId};

use crate::error::{Result, StoreError};

/// How long a claim that was never finished blocks another: after it, the
/// instance holding it is taken to have crashed and the refill can be
/// claimed again (with the same key).
pub const AUTO_REFILL_CLAIM_TTL: TimeDelta = TimeDelta::minutes(10);

/// An account's refill bookkeeping, read under its lock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefillState {
    /// The number of the account's next (or current) refill.
    pub seq: i64,
    /// When the current claim was made; `None` when nobody holds one.
    pub claimed_at: Option<DateTime<Utc>>,
    /// The amount refill `seq` was first claimed for. Kept until the
    /// refill is finished, so a retry sends Stripe the same request.
    pub amount_cents: Option<i64>,
}

/// A refill one caller may charge: the only claim on its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefillClaim {
    /// The account to refill.
    pub user_id: UserId,
    /// The refill's number on the account.
    pub seq: i64,
    /// What to charge, in cents.
    pub amount_cents: i64,
    /// The Stripe customer whose saved card is charged.
    pub stripe_customer_id: String,
}

/// How a refill's charge ended.
#[derive(Debug, Clone)]
pub enum RefillOutcome {
    /// Stripe charged the card: credit this ledger row (amount and user
    /// must match the claim).
    Paid(CreditTransaction),
    /// Stripe answered and charged nothing (a declined card, say). The
    /// next refill gets a new key.
    Declined,
    /// The charge may or may not have happened (a timeout, a 5xx, a
    /// conflict). The next attempt reuses this refill's key and amount.
    Unknown,
}

impl RefillClaim {
    /// The claim to make on `account` at `now`, when a refill is due: the
    /// setting is on, the balance is below its trigger, the account has a
    /// Stripe customer, and nobody holds a claim younger than
    /// [`AUTO_REFILL_CLAIM_TTL`].
    #[must_use]
    pub fn due(account: &Account, state: &RefillState, now: DateTime<Utc>) -> Option<Self> {
        let settings = account.auto_refill.as_ref().filter(|r| r.enabled)?;
        if account.balance_cents >= settings.trigger_below_cents {
            return None;
        }
        let stripe_customer_id = account.stripe_customer_id.clone()?;
        if state
            .claimed_at
            .is_some_and(|t| t > now - AUTO_REFILL_CLAIM_TTL)
        {
            return None;
        }
        Some(Self {
            user_id: account.user_id,
            seq: state.seq,
            amount_cents: state.amount_cents.unwrap_or(settings.refill_amount_cents),
            stripe_customer_id,
        })
    }

    /// The Stripe `Idempotency-Key` of this refill: the same for every
    /// attempt at it, from any instance.
    #[must_use]
    pub fn idempotency_key(&self) -> String {
        format!("z-billing-auto-refill-{}-{}", self.user_id, self.seq)
    }

    /// Whether `tx` is this claim's credit: its user and amount.
    #[must_use]
    pub fn matches(&self, tx: &CreditTransaction) -> bool {
        tx.user_id == self.user_id && tx.amount_cents == self.amount_cents
    }
}

impl RefillOutcome {
    /// Whether the outcome moves the account to its next refill number.
    #[must_use]
    pub fn advances(&self) -> bool {
        !matches!(self, Self::Unknown)
    }

    /// A paid outcome must credit the claim's user its (positive) amount.
    pub(crate) fn check_against(&self, claim: &RefillClaim) -> Result<()> {
        match self {
            Self::Paid(tx) if !claim.matches(tx) || tx.amount_cents <= 0 => {
                Err(StoreError::InvalidAmount {
                    operation: "finish_auto_refill",
                    amount_cents: tx.amount_cents,
                })
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use z_billing_core::AutoRefill;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_760_000_000, 0).unwrap()
    }

    fn account(balance: i64, enabled: bool, customer: bool) -> Account {
        let mut account = Account::new(UserId::generate());
        account.balance_cents = balance;
        account.auto_refill = Some(AutoRefill {
            enabled,
            trigger_below_cents: 500,
            refill_amount_cents: 2500,
        });
        account.stripe_customer_id = customer.then(|| "cus_1".to_string());
        account
    }

    #[test]
    fn a_refill_is_due_only_when_every_condition_holds() {
        let fresh = Some(now() - TimeDelta::minutes(1));
        let expired = Some(now() - AUTO_REFILL_CLAIM_TTL - TimeDelta::seconds(1));
        let cases = [
            ("due", account(499, true, true), None, true),
            ("at the trigger", account(500, true, true), None, false),
            ("disabled", account(0, false, true), None, false),
            ("no customer", account(0, true, false), None, false),
            ("claimed", account(0, true, true), fresh, false),
            ("expired claim", account(0, true, true), expired, true),
        ];
        for (name, account, claimed_at, due) in cases {
            let state = RefillState {
                seq: 3,
                claimed_at,
                amount_cents: None,
            };
            let claim = RefillClaim::due(&account, &state, now());
            assert_eq!(claim.is_some(), due, "{name}");
        }
        let mut no_settings = account(0, true, true);
        no_settings.auto_refill = None;
        assert!(RefillClaim::due(&no_settings, &RefillState::default(), now()).is_none());
    }

    #[test]
    fn a_retried_refill_keeps_its_key_and_amount() {
        let account = account(0, true, true);
        let state = RefillState {
            seq: 7,
            claimed_at: None,
            amount_cents: Some(1000),
        };
        let claim = RefillClaim::due(&account, &state, now()).unwrap();
        assert_eq!(claim.amount_cents, 1000);
        assert_eq!(claim.seq, 7);
        assert_eq!(
            claim.idempotency_key(),
            format!("z-billing-auto-refill-{}-7", account.user_id)
        );
        let first = RefillClaim::due(&account, &RefillState::default(), now()).unwrap();
        assert_eq!(first.amount_cents, 2500);
        assert_ne!(first.idempotency_key(), claim.idempotency_key());
    }

    #[test]
    fn only_an_unknown_outcome_keeps_the_number() {
        assert!(RefillOutcome::Declined.advances());
        assert!(!RefillOutcome::Unknown.advances());
    }
}
