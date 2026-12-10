//! Credit requests and the guards that make a grant happen at most once.
//!
//! A guard is checked inside the store's credit operation, while the
//! account is locked, so two concurrent requests for the same grant can't
//! both pass it. Every store implementation uses [`CreditGuard::allows`]
//! and [`CreditGuard::stamps`], so they agree on the rules.

use chrono::{DateTime, Utc};
use z_billing_core::CreditTransaction;

/// The condition a credit must meet, checked under the account's lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditGuard {
    /// Always credit (purchases, refills, admin credits, prorated grants).
    Always,
    /// Only while the signup grant was never issued; stamps
    /// `signup_grant_at`.
    SignupOnce,
    /// Only after the signup grant, and when the last daily grant was
    /// before `day_start`; stamps `last_daily_grant_at`.
    DailyOnce {
        /// The start of the current day (UTC).
        day_start: DateTime<Utc>,
    },
    /// Only after the signup grant, and when the last monthly grant was at
    /// or before `cutoff` (or never); stamps `last_monthly_grant_at`.
    MonthlyAfter {
        /// The latest last grant that still allows a new one.
        cutoff: DateTime<Utc>,
    },
    /// Always credit, and stamp `last_monthly_grant_at` (a paid renewal).
    MonthlyRenewal,
    /// Only while the account has no `referral_bonus` transaction.
    ReferralOnce,
    /// Only while the account has fewer than `max` `referral_bonus`
    /// transactions, its own invitee bonus included: the inviter's cap.
    ReferralsBelow {
        /// The most referral bonuses an account may hold.
        max: i64,
    },
}

/// What a guard reads from the locked account.
#[derive(Debug, Clone, Copy, Default)]
pub struct GrantState {
    /// When the signup grant was issued.
    pub signup_grant_at: Option<DateTime<Utc>>,
    /// When the last daily grant was issued.
    pub last_daily_grant_at: Option<DateTime<Utc>>,
    /// When the last monthly grant was issued.
    pub last_monthly_grant_at: Option<DateTime<Utc>>,
    /// How many `referral_bonus` transactions the account has.
    pub referral_bonuses: i64,
}

/// The grant stamps a credit sets; `None` leaves a stamp as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GrantStamps {
    /// New `signup_grant_at`.
    pub signup_grant_at: Option<DateTime<Utc>>,
    /// New `last_daily_grant_at`.
    pub last_daily_grant_at: Option<DateTime<Utc>>,
    /// New `last_monthly_grant_at`.
    pub last_monthly_grant_at: Option<DateTime<Utc>>,
}

impl CreditGuard {
    /// Whether the guard lets the credit through for an account in `state`.
    #[must_use]
    pub fn allows(self, state: &GrantState) -> bool {
        let signed_up = state.signup_grant_at.is_some();
        match self {
            Self::Always | Self::MonthlyRenewal => true,
            Self::SignupOnce => !signed_up,
            Self::DailyOnce { day_start } => {
                signed_up && state.last_daily_grant_at.is_none_or(|t| t < day_start)
            }
            Self::MonthlyAfter { cutoff } => {
                signed_up && state.last_monthly_grant_at.is_none_or(|t| t <= cutoff)
            }
            Self::ReferralOnce => state.referral_bonuses == 0,
            Self::ReferralsBelow { max } => state.referral_bonuses < max,
        }
    }

    /// The stamps a credit that passed this guard sets, at time `now`.
    #[must_use]
    pub fn stamps(self, now: DateTime<Utc>) -> GrantStamps {
        let mut stamps = GrantStamps::default();
        match self {
            Self::SignupOnce => stamps.signup_grant_at = Some(now),
            Self::DailyOnce { .. } => stamps.last_daily_grant_at = Some(now),
            Self::MonthlyAfter { .. } | Self::MonthlyRenewal => {
                stamps.last_monthly_grant_at = Some(now);
            }
            Self::Always | Self::ReferralOnce | Self::ReferralsBelow { .. } => {}
        }
        stamps
    }

    /// Whether checking the guard needs the referral-bonus lookup.
    #[must_use]
    pub fn needs_referral_lookup(self) -> bool {
        matches!(self, Self::ReferralOnce | Self::ReferralsBelow { .. })
    }
}

/// A credit to an account: the ledger row to write and its guard.
///
/// The store takes the amount, the user and the type from `transaction`,
/// and replaces its `balance_after_cents` with the balance it computed
/// under the lock.
#[derive(Debug, Clone)]
pub struct CreditRequest {
    /// The ledger row; `amount_cents` must be positive.
    pub transaction: CreditTransaction,
    /// The condition the credit must meet.
    pub guard: CreditGuard,
}

impl CreditRequest {
    /// A credit that is always applied.
    #[must_use]
    pub fn always(transaction: CreditTransaction) -> Self {
        Self {
            transaction,
            guard: CreditGuard::Always,
        }
    }

    /// A credit applied only when `guard` allows it.
    #[must_use]
    pub fn guarded(transaction: CreditTransaction, guard: CreditGuard) -> Self {
        Self { transaction, guard }
    }

    /// The amount to add to `lifetime_purchased_cents` and to
    /// `lifetime_granted_cents`, in that order.
    #[must_use]
    pub fn lifetime_split(&self) -> (i64, i64) {
        let amount = self.transaction.amount_cents;
        if self.transaction.transaction_type.is_paid() {
            (amount, 0)
        } else {
            (0, amount)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn at(hours: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap() + Duration::hours(hours)
    }

    fn signed_up() -> GrantState {
        GrantState {
            signup_grant_at: Some(at(0)),
            ..GrantState::default()
        }
    }

    #[test]
    fn signup_once_allows_only_before_the_signup_grant() {
        assert!(CreditGuard::SignupOnce.allows(&GrantState::default()));
        assert!(!CreditGuard::SignupOnce.allows(&signed_up()));
    }

    #[test]
    fn daily_once_needs_signup_and_a_grant_before_today() {
        let guard = CreditGuard::DailyOnce { day_start: at(24) };
        assert!(!guard.allows(&GrantState::default()));
        assert!(guard.allows(&signed_up()));
        let yesterday = GrantState {
            last_daily_grant_at: Some(at(23)),
            ..signed_up()
        };
        assert!(guard.allows(&yesterday));
        let today = GrantState {
            last_daily_grant_at: Some(at(24)),
            ..signed_up()
        };
        assert!(!guard.allows(&today));
    }

    #[test]
    fn monthly_after_needs_signup_and_an_old_grant() {
        let guard = CreditGuard::MonthlyAfter { cutoff: at(0) };
        assert!(!guard.allows(&GrantState::default()));
        assert!(guard.allows(&signed_up()));
        let recent = GrantState {
            last_monthly_grant_at: Some(at(1)),
            ..signed_up()
        };
        assert!(!guard.allows(&recent));
        let old = GrantState {
            last_monthly_grant_at: Some(at(0)),
            ..signed_up()
        };
        assert!(guard.allows(&old));
    }

    #[test]
    fn referral_once_allows_only_without_a_bonus() {
        assert!(CreditGuard::ReferralOnce.allows(&GrantState::default()));
        let granted = GrantState {
            referral_bonuses: 1,
            ..GrantState::default()
        };
        assert!(!CreditGuard::ReferralOnce.allows(&granted));
    }

    #[test]
    fn referrals_below_allows_only_under_the_cap() {
        let guard = CreditGuard::ReferralsBelow { max: 2 };
        assert!(guard.needs_referral_lookup());
        let with = |referral_bonuses| GrantState {
            referral_bonuses,
            ..GrantState::default()
        };
        assert!(guard.allows(&with(0)));
        assert!(guard.allows(&with(1)));
        assert!(!guard.allows(&with(2)));
        assert!(!CreditGuard::ReferralsBelow { max: 0 }.allows(&with(0)));
        assert_eq!(guard.stamps(at(0)), GrantStamps::default());
    }

    #[test]
    fn each_guard_sets_its_own_stamp() {
        let now = at(5);
        assert_eq!(CreditGuard::Always.stamps(now), GrantStamps::default());
        assert_eq!(
            CreditGuard::SignupOnce.stamps(now).signup_grant_at,
            Some(now)
        );
        assert_eq!(
            CreditGuard::DailyOnce { day_start: now }
                .stamps(now)
                .last_daily_grant_at,
            Some(now)
        );
        assert_eq!(
            CreditGuard::MonthlyRenewal
                .stamps(now)
                .last_monthly_grant_at,
            Some(now)
        );
    }
}
