//! The tools that read, and the token never leaking.

use super::support::*;
use crate::render_network::fake::FakeRender;
use crate::render_network::{AccessToken, RenderError, RenderOp, Renderer, Scene};
use serde_json::json;
use std::sync::Arc;

#[test]
fn the_token_is_trimmed_checked_and_never_printed() {
    let token = AccessToken::new(&format!("  {TOKEN}\n")).unwrap();
    assert!(token.matches(TOKEN));
    assert_eq!(
        format!("{token:?} {token}"),
        "AccessToken(***) AccessToken(***)"
    );
    for bad in ["", "   ", "two words", "tab\there", &"x".repeat(4097)] {
        let error = AccessToken::new(bad).unwrap_err();
        assert!(matches!(error, RenderError::InvalidToken { .. }), "{bad:?}");
        if bad.len() > 3 {
            assert!(!error.to_string().contains(bad.trim()), "{error}");
        }
    }
}

#[tokio::test]
async fn account_masks_the_email_and_shows_the_month_s_spend() {
    let fake = fake();
    let session = session(&fake);
    call_ok(&session, RenderOp::CreateJob, job_args()).await;
    let account = call_ok(&session, RenderOp::Account, json!({})).await;
    assert_eq!(account["email"], "a***@example.com");
    assert_eq!(account["balance_credits"], 100.0);
    assert_eq!(account["month"], "2026-12");
    assert_eq!(account["spent_this_month_credits"], 10.0);
    assert_eq!(account["max_credits_per_month"], 100.0);
}

#[tokio::test]
async fn lists_keep_to_their_limit_and_say_the_total() {
    let mut fake = FakeRender::new(TOKEN);
    for n in 0..3 {
        fake = fake.with_scene(Scene {
            id: format!("scene-{n}"),
            name: format!("Shot {n}"),
            renderer: Some(Renderer::Cycles),
            ready: true,
            targets: vec!["Camera".to_string()],
        });
    }
    let session = session(&Arc::new(fake));
    let answer = call_ok(&session, RenderOp::ListScenes, json!({"limit": 2})).await;
    assert_eq!(answer["scenes"].as_array().unwrap().len(), 2);
    assert_eq!(
        (answer["shown"].as_u64(), answer["total"].as_u64()),
        (Some(2), Some(3))
    );
    assert_eq!(answer["scenes"][0]["renderer"], "cycles");
}

#[tokio::test]
async fn an_estimate_names_what_it_lacks_instead_of_guessing() {
    let fake = fake();
    let mut session = session(&fake);
    session.limits.economy_rate = None;
    let args = json!({"tier": "economy", "first_frame": 1, "last_frame": 10});
    let answer = call_ok(&session, RenderOp::Estimate, args).await;
    assert_eq!(answer["estimate"]["credits"], serde_json::Value::Null);
    assert_eq!(
        answer["estimate"]["missing"],
        json!(["seconds_per_frame", "economy_credits_per_obh"])
    );
    assert_eq!(answer["within_limits"], serde_json::Value::Null);
}

#[tokio::test]
async fn an_estimate_says_whether_the_job_fits_the_limits() {
    let fake = fake();
    let session = session(&fake);
    let args = with(job_args(), &json!({"scene_id": null}));
    let answer = call_ok(&session, RenderOp::Estimate, args).await;
    assert_eq!(answer["estimate"]["credits"], 10.0);
    assert_eq!(answer["within_limits"], true);
    let big = with(job_args(), &json!({"last_frame": 40, "ob_score": 2000}));
    let answer = call_ok(&session, RenderOp::Estimate, big).await;
    let credits = answer["estimate"]["credits"].as_f64().unwrap();
    assert!((credits - 80.0).abs() < 1e-9, "{credits}");
    assert_eq!(answer["within_limits"], false);
    let gold = json!({"tier": "gold", "first_frame": 1, "last_frame": 2});
    let error = call_err(&session, RenderOp::Estimate, gold).await;
    assert!(
        error.contains("`tier` must be economy or priority"),
        "{error}"
    );
}

#[tokio::test]
async fn a_rejected_token_is_reported_without_the_token() {
    let fake = Arc::new(FakeRender::new("some-other-token"));
    let session = session(&fake);
    let error = call_err(&session, RenderOp::Account, json!({})).await;
    assert!(
        error.contains("rejected the access token (HTTP 401)"),
        "{error}"
    );
}
