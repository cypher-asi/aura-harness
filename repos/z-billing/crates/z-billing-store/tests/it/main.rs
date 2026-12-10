//! The store's integration tests: one conformance suite, run on
//! `MemoryStore` always and on `PgStore` when a test database is named.
//!
//! The Postgres runs read `Z_BILLING_TEST_DATABASE_URL`, else
//! `AURA_DB_TEST_URL` (the merge queue's throwaway Postgres). They never
//! read `DATABASE_URL`, which may name a real database. Without either
//! they print `skipped` and pass. Each test makes a schema of its own,
//! migrates it and drops it.
//!
//! ```sh
//! docker compose -f dev-postgres/compose.yaml up -d
//! Z_BILLING_TEST_DATABASE_URL=postgres://zbilling:zbilling@127.0.0.1:5433/zbilling \
//!     cargo test -p z-billing-store --test it
//! ```

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod conformance;
mod fixtures;
mod live;

/// One `#[tokio::test]` per conformance check and backend.
macro_rules! conformance_tests {
    ($($name:ident),* $(,)?) => {
        mod memory {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $name() {
                    let store = std::sync::Arc::new(z_billing_store::MemoryStore::new());
                    crate::conformance::$name(store).await;
                }
            )*
        }

        mod postgres {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $name() {
                    let Some(db) = z_billing_store::testing::TestDb::create().await.unwrap() else {
                        return;
                    };
                    crate::conformance::$name(db.store()).await;
                    db.drop_schema().await.unwrap();
                }
            )*
        }
    };
}

conformance_tests!(
    account_round_trips,
    create_account_inserts_only_once,
    put_account_leaves_money_and_stamps_alone,
    concurrent_edits_keep_each_other,
    edit_account_saves_profile_only,
    get_or_create_account_is_safe_under_contention,
    finds_an_account_by_stripe_customer,
    delete_account_refuses_history,
    credit_writes_ledger_and_counters,
    credit_rejects_bad_requests,
    usage_debits_once_per_event,
    insufficient_credits_write_nothing,
    each_guard_grants_once_under_contention,
    the_referral_cap_holds_under_contention,
    concurrent_debits_never_overdraw,
    concurrent_duplicate_usage_debits_once,
    ledger_queries_filter_and_page,
    webhook_claims_complete_and_release,
    stale_webhook_claims_can_be_retaken,
    concurrent_webhook_claims_have_one_winner,
    concurrent_refill_claims_have_one_winner,
    a_paid_refill_is_credited_once,
    only_an_unknown_refill_keeps_its_key,
    stale_refill_claims_can_be_retaken,
    refill_claims_check_their_inputs,
);
