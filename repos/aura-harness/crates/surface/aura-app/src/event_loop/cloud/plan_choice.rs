//! Which of a user's plan accounts a managed cloud machine gets: the one
//! this app's own model calls would take.
//!
//! Turns here move between a plan's accounts as their usage limits run
//! out, keeping what they learn in the usage book
//! ([`crate::harness::plan_book`]). A managed machine is handed one
//! account's grant; choosing it from the same book keeps a machine off
//! an account that is out while another has room.
//!
//! ## Invariants
//!
//! - Choosing an account never counts as a call it served: only a model
//!   call that worked lifts a limit from the book.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use aura_core_auth::PlanAccount;
use aura_engine_cloud::plans::PlanChoice;
use aura_model::plan_pool::Hold;
use aura_model::PlanBook;

/// A [`PlanChoice`] over the app's usage book.
pub(super) struct BookChoice {
    book: Arc<PlanBook>,
    /// The time, in Unix seconds
    clock: fn() -> u64,
}

impl BookChoice {
    /// The choice `book` makes, at the system's time.
    pub(super) fn new(book: Arc<PlanBook>) -> Self {
        Self {
            book,
            clock: now_unix,
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl PlanChoice for BookChoice {
    fn rank(&self, accounts: Vec<PlanAccount>, model: &str) -> Vec<PlanAccount> {
        // No conversation's account is preferred: a machine keeps the
        // grant it has until its next selection anyway.
        self.book.rank(&accounts, model, None, (self.clock)())
    }

    fn limited_until(&self, account: &str, model: &str) -> Option<u64> {
        match self.book.hold(account, model, (self.clock)()) {
            Some(Hold::Limit(limit)) => Some(limit.until),
            Some(Hold::SignIn | Hold::Near(_)) | None => None,
        }
    }

    fn limited(&self, account: &str, until: u64) {
        // The machine's refusal names no window: it holds every model.
        self.book.limited(account, None, until, (self.clock)());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_auth::ProviderKind;

    const NOW: u64 = 1_800_000_000;
    const MODEL: &str = "claude/claude-fable-5-2";

    fn account(id: &str) -> PlanAccount {
        PlanAccount {
            id: id.to_string(),
            provider: ProviderKind::Claude,
            label: format!("{id}@example.test"),
            plan: None,
        }
    }

    fn choice() -> (BookChoice, Arc<PlanBook>) {
        let book = Arc::new(PlanBook::in_memory());
        let choice = BookChoice {
            book: Arc::clone(&book),
            clock: || NOW,
        };
        (choice, book)
    }

    fn ids(accounts: &[PlanAccount]) -> Vec<&str> {
        accounts.iter().map(|account| account.id.as_str()).collect()
    }

    #[test]
    fn an_account_out_of_its_limit_is_handed_last_and_says_when_it_is_back() {
        let (choice, book) = choice();
        let both = vec![account("first"), account("second")];
        assert_eq!(
            ids(&choice.rank(both.clone(), MODEL)),
            ["first", "second"],
            "link order while nothing is known"
        );
        assert_eq!(choice.limited_until("first", MODEL), None);

        // As a turn here notes the weekly limit Anthropic refused it for.
        let reset = NOW + 36 * 60 * 60;
        book.limited("first", Some("7d_overage_included"), reset, NOW);
        assert_eq!(ids(&choice.rank(both.clone(), MODEL)), ["second", "first"]);
        assert_eq!(choice.limited_until("first", MODEL), Some(reset));
        assert_eq!(choice.limited_until("second", MODEL), None);

        // Choosing is not a served call: the limit stands.
        choice.rank(both, MODEL);
        assert_eq!(choice.limited_until("first", MODEL), Some(reset));
    }

    #[test]
    fn a_limit_a_machine_met_holds_every_model_of_the_account_until_it_ends() {
        let (choice, book) = choice();
        let both = vec![account("first"), account("second")];
        let until = NOW + 60 * 60;
        choice.limited("first", until);
        for model in [MODEL, "claude/claude-opus-5-5"] {
            assert_eq!(ids(&choice.rank(both.clone(), model)), ["second", "first"]);
            assert_eq!(choice.limited_until("first", model), Some(until));
        }
        // A call the account then serves here lifts it, as for any limit.
        book.served("first", MODEL, None, NOW + 1);
        assert_eq!(choice.limited_until("first", MODEL), None);
    }

    #[test]
    fn with_every_account_out_the_soonest_back_is_first() {
        let (choice, book) = choice();
        book.limited("first", Some("7d"), NOW + 500, NOW);
        book.limited("second", Some("7d"), NOW + 100, NOW);
        let ranked = choice.rank(vec![account("first"), account("second")], MODEL);
        assert_eq!(ids(&ranked), ["second", "first"]);
        assert_eq!(choice.limited_until("second", MODEL), Some(NOW + 100));
    }
}
