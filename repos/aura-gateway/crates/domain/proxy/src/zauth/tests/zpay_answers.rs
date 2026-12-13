//! zpay's answers to the gateway: a 401 gets one retry with a new token,
//! a 403 or a 503 none, and each failure is billing unavailable.

use super::*;

#[tokio::test]
async fn a_401_gets_a_new_token_and_retries_once() {
    let h = harness().await;
    h.zpay_answers(&[401]);

    h.check().await.expect("the retry succeeds");
    let calls = h.stub.calls();
    assert_eq!(calls.len(), 2);
    assert_ne!(bearer(&calls[0]), bearer(&calls[1]), "a new token");
    assert_eq!(calls[0].body, calls[1].body);
    assert_eq!(h.logins(), 2, "a fresh challenge sign-in, not a refresh");
    assert_eq!(h.refreshes(), 0);
}

#[tokio::test]
async fn a_second_401_is_billing_unavailable_without_a_third_try() {
    let h = harness().await;
    h.zpay_answers(&[401, 401, 200]);

    assert_billing_unavailable(h.check().await.unwrap_err());
    assert_eq!(h.stub.calls().len(), 2);
    assert_eq!(h.logins(), 2);
}

#[tokio::test]
async fn a_401_on_a_usage_report_is_retried_once_too() {
    let h = harness().await;
    h.zpay_answers(&[401]);
    let usage = billing::ImageUsage {
        event_id: "evt-2",
        user_id: "user-1",
        provider: "openai",
        model: "gpt-image-2",
        cost_cents: 4,
    };
    billing::report_image_usage(&h.zpay, &usage)
        .await
        .expect("the retry succeeds");
    let calls = h.stub.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c.path == "/v1/usage"));
    assert_ne!(bearer(&calls[0]), bearer(&calls[1]));
}

#[tokio::test]
async fn a_403_is_not_retried_and_keeps_the_token() {
    let h = harness().await;
    h.zpay_answers(&[403]);

    let error = h.check().await.unwrap_err();
    assert!(error.to_string().contains("403"), "{error}");
    assert_billing_unavailable(error);
    assert_eq!(h.stub.calls().len(), 1, "no retry on 403");
    assert_eq!(h.logins(), 1);

    // The token itself was fine: the next call reuses it.
    h.check().await.unwrap();
    assert_eq!(h.logins(), 1);
}

#[tokio::test]
async fn a_503_is_billing_unavailable_and_keeps_the_token() {
    let h = harness().await;
    h.zpay_answers(&[503]);

    let error = h.check().await.unwrap_err();
    assert!(error.to_string().contains("503"), "{error}");
    assert_billing_unavailable(error);
    assert_eq!(h.stub.calls().len(), 1, "no retry on 503");

    h.check().await.unwrap();
    assert_eq!(h.logins(), 1);
}

#[tokio::test]
async fn a_failed_debit_is_billing_unavailable() {
    let h = harness().await;
    h.zpay_answers(&[500]);
    let usage = billing::ImageUsage {
        event_id: "evt-3",
        user_id: "user-1",
        provider: "openai",
        model: "gpt-image-2",
        cost_cents: 4,
    };
    let error = billing::report_image_usage(&h.zpay, &usage)
        .await
        .unwrap_err();
    assert_billing_unavailable(error);
    assert_eq!(h.stub.calls().len(), 1, "no retry on 500");
}
