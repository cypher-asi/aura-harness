//! `POST /v1/credits/referral-grant`: paid only against the invitee's
//! signup record (`referred_by`), once per invitee, and to an inviter only
//! up to its cap (`REFERRAL_INVITER_CAP`, 20 by default).

#![allow(
    clippy::similar_names,
    reason = "inviter and invitee are the referral's own names"
)]

use serde_json::{json, Value};
use z_billing_core::{TransactionType, UserId};
use z_billing_store::Store;

use crate::common::{TestHarness, TEST_SERVICE_KEY};

const AMOUNT: i64 = 5000;
const CAP: usize = 20;

/// Give `user_id` its signup grant, recording `referred_by`.
async fn sign_up(harness: &TestHarness, user_id: &UserId, referred_by: Option<&UserId>) {
    harness
        .server
        .post("/v1/credits/signup-grant")
        .add_header("x-api-key", TEST_SERVICE_KEY)
        .json(&json!({
            "user_id": user_id.to_string(),
            "referred_by": referred_by.map(ToString::to_string),
        }))
        .await
        .assert_status_ok();
}

fn grant_body(inviter: &UserId, invitee: &UserId) -> Value {
    json!({
        "inviter_user_id": inviter.to_string(),
        "invitee_user_id": invitee.to_string(),
    })
}

/// Ask for the referral grant; returns the status and body.
async fn referral(harness: &TestHarness, inviter: &UserId, invitee: &UserId) -> (u16, Value) {
    let response = harness
        .server
        .post("/v1/credits/referral-grant")
        .add_header("x-api-key", TEST_SERVICE_KEY)
        .json(&grant_body(inviter, invitee))
        .await;
    let status = response.status_code().as_u16();
    (status, response.json())
}

async fn referral_bonuses(harness: &TestHarness, user_id: &UserId) -> usize {
    let rows = harness
        .store
        .list_transactions_by_user(user_id, 1000, 0)
        .await
        .unwrap();
    rows.iter()
        .filter(|tx| tx.transaction_type == TransactionType::ReferralBonus)
        .count()
}

#[tokio::test]
async fn a_referred_signup_pays_both_sides_once() {
    let harness = TestHarness::new();
    let (inviter, invitee) = (UserId::generate(), UserId::generate());
    sign_up(&harness, &invitee, Some(&inviter)).await;

    let (status, body) = referral(&harness, &inviter, &invitee).await;
    assert_eq!(status, 200);
    assert_eq!(body["granted"], true);
    assert_eq!(body["invitee_amount_cents"], AMOUNT);
    assert_eq!(body["inviter_amount_cents"], AMOUNT);
    assert_eq!(body["invitee_balance_cents"], 5000 + AMOUNT);
    assert_eq!(body["inviter_balance_cents"], AMOUNT);

    let (status, body) = referral(&harness, &inviter, &invitee).await;
    assert_eq!(status, 200);
    assert_eq!(body["granted"], false);
    assert_eq!(body["reason"], "already_granted");
    assert_eq!(harness.balance(&inviter).await, AMOUNT);
    assert_eq!(harness.balance(&invitee).await, 5000 + AMOUNT);
}

#[tokio::test]
async fn an_invitee_without_an_account_is_refused_and_nothing_is_created() {
    let harness = TestHarness::new();
    let (inviter, invitee) = (UserId::generate(), UserId::generate());
    let (status, _) = referral(&harness, &inviter, &invitee).await;
    assert_eq!(status, 404);
    assert!(harness.store_has_no_account(&invitee).await);
    assert!(harness.store_has_no_account(&inviter).await);
}

#[tokio::test]
async fn only_the_recorded_inviter_is_paid() {
    let harness = TestHarness::new();
    let (real, claimed, invitee) = (UserId::generate(), UserId::generate(), UserId::generate());
    sign_up(&harness, &invitee, Some(&real)).await;
    let (status, body) = referral(&harness, &claimed, &invitee).await;
    assert_eq!(status, 200);
    assert_eq!(body["granted"], false);
    assert_eq!(body["reason"], "not_referred_by_inviter");
    assert!(harness.store_has_no_account(&claimed).await);
    assert_eq!(referral_bonuses(&harness, &invitee).await, 0);

    let unreferred = UserId::generate();
    sign_up(&harness, &unreferred, None).await;
    let (_, body) = referral(&harness, &claimed, &unreferred).await;
    assert_eq!(body["reason"], "not_referred_by_inviter");
}

#[tokio::test]
async fn an_invitee_that_never_signed_up_is_refused() {
    let harness = TestHarness::new();
    let (inviter, invitee) = (UserId::generate(), UserId::generate());
    let mut account = z_billing_core::Account::new(invitee);
    account.referred_by = Some(inviter.to_string());
    harness.store.put_account(&account).await.unwrap();
    let (status, body) = referral(&harness, &inviter, &invitee).await;
    assert_eq!(status, 200);
    assert_eq!(body["reason"], "invitee_not_signed_up");
    assert_eq!(harness.balance(&invitee).await, 0);
}

#[tokio::test]
async fn the_same_user_on_both_sides_is_a_bad_request() {
    let harness = TestHarness::new();
    let user = UserId::generate();
    sign_up(&harness, &user, Some(&user)).await;
    let (status, _) = referral(&harness, &user, &user).await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn an_inviter_stops_earning_at_its_cap_but_invitees_still_get_theirs() {
    let harness = TestHarness::new();
    let inviter = UserId::generate();
    for _ in 0..CAP {
        let invitee = UserId::generate();
        sign_up(&harness, &invitee, Some(&inviter)).await;
        let (_, body) = referral(&harness, &inviter, &invitee).await;
        assert_eq!(body["inviter_amount_cents"], AMOUNT);
    }
    let capped_total = i64::try_from(CAP).unwrap() * AMOUNT;
    assert_eq!(harness.balance(&inviter).await, capped_total);

    let late = UserId::generate();
    sign_up(&harness, &late, Some(&inviter)).await;
    let (status, body) = referral(&harness, &inviter, &late).await;
    assert_eq!(status, 200);
    assert_eq!(body["granted"], true);
    assert_eq!(body["invitee_amount_cents"], AMOUNT);
    assert_eq!(body["inviter_amount_cents"], 0);
    assert_eq!(body["inviter_balance_cents"], capped_total);
    assert_eq!(harness.balance(&late).await, 5000 + AMOUNT);
    assert_eq!(referral_bonuses(&harness, &inviter).await, CAP);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_inviter_cap_holds_under_parallel_grants() {
    let harness = TestHarness::new();
    let inviter = UserId::generate();
    let mut invitees = Vec::new();
    for _ in 0..CAP + 5 {
        let invitee = UserId::generate();
        sign_up(&harness, &invitee, Some(&inviter)).await;
        invitees.push(invitee);
    }
    let base_url = harness.serve_http().await;
    let client = reqwest::Client::new();
    let calls: Vec<_> = invitees
        .iter()
        .map(|invitee| {
            let request = client
                .post(format!("{base_url}/v1/credits/referral-grant"))
                .header("x-api-key", TEST_SERVICE_KEY)
                .json(&grant_body(&inviter, invitee));
            tokio::spawn(async move { request.send().await.unwrap().status().as_u16() })
        })
        .collect();
    for call in calls {
        assert_eq!(call.await.unwrap(), 200);
    }
    assert_eq!(referral_bonuses(&harness, &inviter).await, CAP);
    let capped_total = i64::try_from(CAP).unwrap() * AMOUNT;
    assert_eq!(harness.balance(&inviter).await, capped_total);
}
