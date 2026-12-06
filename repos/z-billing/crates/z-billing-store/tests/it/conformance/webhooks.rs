//! Webhook claims: claim, complete, release and the stale-claim TTL.

use std::sync::Arc;

use chrono::Duration;
use z_billing_store::{Store, WEBHOOK_CLAIM_TTL};

use super::race;
use crate::fixtures::fixed_time;

pub async fn webhook_claims_complete_and_release(store: Arc<dyn Store>) {
    let now = fixed_time();
    assert!(store
        .claim_webhook_event("evt_a", "stripe", now)
        .await
        .unwrap());
    assert!(!store
        .claim_webhook_event("evt_a", "stripe", now)
        .await
        .unwrap());

    // A failed handler releases its claim, so the retry is handled.
    store.release_webhook_event("evt_a").await.unwrap();
    assert!(store
        .claim_webhook_event("evt_a", "stripe", now)
        .await
        .unwrap());

    // A completed event is never handled again, and can't be released.
    store.complete_webhook_event("evt_a").await.unwrap();
    store.release_webhook_event("evt_a").await.unwrap();
    assert!(!store
        .claim_webhook_event("evt_a", "stripe", now)
        .await
        .unwrap());
    let later = now + WEBHOOK_CLAIM_TTL * 10;
    assert!(!store
        .claim_webhook_event("evt_a", "stripe", later)
        .await
        .unwrap());
}

pub async fn stale_webhook_claims_can_be_retaken(store: Arc<dyn Store>) {
    let now = fixed_time();
    assert!(store
        .claim_webhook_event("evt_b", "lago", now)
        .await
        .unwrap());
    let fresh = now + WEBHOOK_CLAIM_TTL - Duration::seconds(1);
    assert!(!store
        .claim_webhook_event("evt_b", "lago", fresh)
        .await
        .unwrap());
    let stale = now + WEBHOOK_CLAIM_TTL + Duration::seconds(1);
    assert!(store
        .claim_webhook_event("evt_b", "lago", stale)
        .await
        .unwrap());
    // The new claim restarts the clock.
    assert!(!store
        .claim_webhook_event("evt_b", "lago", stale)
        .await
        .unwrap());
}

pub async fn concurrent_webhook_claims_have_one_winner(store: Arc<dyn Store>) {
    let results = race(&store, 20, |store, _| async move {
        let now = fixed_time();
        store
            .claim_webhook_event("evt_c", "stripe", now)
            .await
            .unwrap()
    })
    .await;
    assert_eq!(results.iter().filter(|won| **won).count(), 1);
}
