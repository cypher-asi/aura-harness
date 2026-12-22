//! Which of its owner's plan accounts a managed machine gets.
//!
//! The Aura API takes one account's grant per machine, at its launch and
//! at each model selection. The hub hands the account with the most left
//! ([`PlanChoice`]), as turns on this computer take it, and refuses
//! before anything is asked of the fleet when every account is out: a
//! machine launched on a spent account only fails its first model call.
//!
//! ## Invariants
//!
//! - Without a [`PlanChoice`] the first linked account is handed, as
//!   before there was one.
//! - Which account a member was handed is kept in memory only, by the
//!   member's id; no token or account label is kept or logged.

use std::collections::HashMap;
use std::sync::Arc;

use aura_core_auth::{PlanAccount, ProviderKind};
use aura_core_types::time::{format_duration, now_ms};
use parking_lot::Mutex;

use super::ManagedProvider;
use crate::error::{CloudError, CloudResult};
use crate::plans::PlanChoice;

/// How long an account is passed over after a machine's model call on it
/// met a usage limit. The machine's refusal names no reset, and the hold
/// of the member it stopped is tried again after half an hour
/// (`PLAN_PROBE_MS` in the app): the account must still be passed over
/// then, so that try takes another.
const MACHINE_LIMIT_SECS: u64 = 60 * 60;

/// The plan grant a member's machine needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlanAsk<'a> {
    /// The plan.
    pub(crate) kind: ProviderKind,
    /// The model the machine is to call, which says which limits count.
    pub(crate) model: &'a str,
    /// The member the machine is for, by id.
    pub(crate) member: &'a str,
}

impl<'a> PlanAsk<'a> {
    /// The grant of plan `kind` that `member`'s machine needs for `model`.
    pub(crate) const fn new(kind: ProviderKind, model: &'a str, member: &'a str) -> Self {
        Self {
            kind,
            model,
            member,
        }
    }
}

/// What the provider knows of its machines' plan accounts.
#[derive(Default)]
pub(super) struct PlanAccounts {
    choice: Mutex<Option<Arc<dyn PlanChoice>>>,
    /// The account each member (by id) was last handed.
    handed: Mutex<HashMap<String, String>>,
}

fn now_secs() -> u64 {
    now_ms() / 1000
}

/// The refusal when the account to hand is held by a limit until `until`:
/// worded as the model layer words a spent plan, with its reset, so what
/// holds the member reads the wait from it.
fn spent(kind: ProviderKind, accounts: usize, until: u64, now: u64) -> CloudError {
    let which = if accounts > 1 {
        " on every linked account"
    } else {
        ""
    };
    CloudError::PlanLimit(format!(
        "{} plan limit reached{which}; it resets in {}.",
        kind.label(),
        format_duration(until.saturating_sub(now))
    ))
}

impl ManagedProvider {
    /// Note `member` as handed `account`, as a launch on a plan does.
    #[cfg(test)]
    pub(super) fn hand(&self, member: &str, account: &str) {
        self.plan_accounts
            .handed
            .lock()
            .insert(member.to_owned(), account.to_owned());
    }

    /// Choose machines' plan accounts by what `choice` knows of their
    /// usage from now on.
    pub(crate) fn set_plan_choice(&self, choice: Arc<dyn PlanChoice>) {
        *self.plan_accounts.choice.lock() = Some(choice);
    }

    /// The one of `accounts` (the owner's, of `ask`'s plan, in link order)
    /// to hand the machine of `ask`; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [`CloudError::PlanLimit`] when every account is held by a usage
    /// limit, naming the soonest reset.
    pub(super) fn pick_account(
        &self,
        accounts: Vec<PlanAccount>,
        ask: PlanAsk<'_>,
    ) -> CloudResult<Option<PlanAccount>> {
        let PlanAsk {
            kind,
            model,
            member,
        } = ask;
        let choice = self.plan_accounts.choice.lock().clone();
        let count = accounts.len();
        let ranked = match &choice {
            Some(choice) => choice.rank(accounts, model),
            None => accounts,
        };
        let Some(first) = ranked.into_iter().next() else {
            return Ok(None);
        };
        // Limited accounts rank last: the first one limited means all are.
        let held = choice.and_then(|choice| choice.limited_until(&first.id, model));
        let now = now_secs();
        if let Some(until) = held.filter(|until| *until > now) {
            self.plan_accounts.handed.lock().remove(member);
            return Err(spent(kind, count, until, now));
        }
        self.plan_accounts
            .handed
            .lock()
            .insert(member.to_owned(), first.id.clone());
        Ok(Some(first))
    }

    /// The model refused `member`'s machine for a usage limit: pass the
    /// account it was handed over for a while, so its next start takes
    /// another. Nothing is noted for a member handed no account.
    pub(super) fn machine_limited(&self, member: &str) {
        let Some(account) = self.plan_accounts.handed.lock().remove(member) else {
            return;
        };
        let Some(choice) = self.plan_accounts.choice.lock().clone() else {
            return;
        };
        tracing::info!(
            member,
            "a machine's plan account met its usage limit; passing it over"
        );
        choice.limited(&account, now_secs().saturating_add(MACHINE_LIMIT_SECS));
    }
}
