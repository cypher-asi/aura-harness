//! `create_job`, `approve_frames` and `cancel_job`, the guardrail in
//! front of them and the watchdog behind them.

use super::support::*;
use crate::render_network::fake::FakeRender;
use crate::render_network::{ApiCall, JobState, RenderApi, RenderOp, SpendLedger, SpendLimits};
use serde_json::{json, Value};
use std::sync::Arc;

struct Refusal {
    name: &'static str,
    args: Value,
    limits: SpendLimits,
    fake: FakeRender,
    month_spent: f64,
    says: &'static str,
}

fn refusal(name: &'static str, changes: &Value, says: &'static str) -> Refusal {
    Refusal {
        name,
        args: with(job_args(), changes),
        limits: limits(),
        fake: FakeRender::new(TOKEN),
        month_spent: 0.0,
        says,
    }
}

/// Jobs whose shape the limits or the tier refuse.
fn shape_refusals() -> Vec<Refusal> {
    vec![
        refusal(
            "frames",
            &json!({"last_frame": 300}),
            "max_frames_per_job is 250",
        ),
        refusal(
            "tier",
            &json!({"tier": "priority"}),
            "allowed_tiers is economy",
        ),
        refusal("gpus over the limit", &json!({"gpus": 3}), "max_gpus is 2"),
        refusal(
            "gpus over the tier",
            &json!({"gpus": 5}),
            "takes 1 to 4 GPUs",
        ),
        refusal(
            "vram choice",
            &json!({"min_vram_gb": 16}),
            "one of 3, 6, 8, 11 GB",
        ),
        Refusal {
            limits: SpendLimits {
                max_vram_gb: 8,
                ..limits()
            },
            ..refusal(
                "vram limit",
                &json!({"min_vram_gb": 11}),
                "max_vram_gb is 8",
            )
        },
        refusal(
            "auto approve",
            &json!({"auto_approve": true}),
            "Auto Approve is off",
        ),
    ]
}

/// Jobs whose cost the limits or the balance refuse.
fn cost_refusals() -> Vec<Refusal> {
    vec![
        refusal(
            "unknown estimate",
            &json!({"seconds_per_frame": null}),
            "can't be estimated",
        ),
        refusal(
            "per job",
            &json!({"last_frame": 30}),
            "max_credits_per_job is 25.00",
        ),
        Refusal {
            month_spent: 95.0,
            ..refusal("month", &json!({}), "max_credits_per_month is 100.00")
        },
        Refusal {
            fake: FakeRender::new(TOKEN).with_balance(Some(5.0)),
            ..refusal("balance", &json!({}), "the balance is 5.00")
        },
        Refusal {
            fake: FakeRender::new(TOKEN).with_balance(None),
            ..refusal("unknown balance", &json!({}), "gave no credit balance")
        },
    ]
}

#[tokio::test]
async fn every_limit_refuses_the_job_before_anything_is_submitted() {
    for case in shape_refusals().into_iter().chain(cost_refusals()) {
        let fake = Arc::new(case.fake);
        let ledger = Arc::new(SpendLedger::in_memory(clock()));
        if case.month_spent > 0.0 {
            let mut locked = ledger.lock().await.unwrap();
            locked
                .record("old-job", "other", case.month_spent)
                .await
                .unwrap();
        }
        let session = session_with(Arc::clone(&fake) as Arc<dyn RenderApi>, case.limits, ledger);
        let error = call_err(&session, RenderOp::CreateJob, case.args).await;
        assert!(error.contains(case.says), "{}: {error}", case.name);
        assert_eq!(fake.count(ApiCall::CreateJob), 0, "{} submitted", case.name);
    }
}

#[tokio::test]
async fn a_job_within_the_limits_is_submitted_and_recorded_with_its_agent() {
    let fake = fake();
    let session = session(&fake);
    let answer = call_ok(&session, RenderOp::CreateJob, job_args()).await;
    assert_eq!(answer["job"]["id"], "job-1");
    assert_eq!(answer["estimate"]["credits"], 10.0);
    assert_eq!(answer["estimate"]["source"], "local");
    assert_eq!(answer["ledger"], "saved");
    let created = fake.created();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].frames.count(), 10);
    assert!(!created[0].auto_approve);
    let rows = session.ledger.rows().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].job_id.as_str(), rows[0].agent.as_str()),
        ("job-1", AGENT)
    );
    assert_eq!(rows[0].month, "2026-12");
    assert!((rows[0].estimate_credits - 10.0).abs() < 1e-9);
}

#[tokio::test]
async fn render_s_own_estimate_wins_over_the_formula() {
    let fake = Arc::new(FakeRender::new(TOKEN).with_estimate(Some(3.5)));
    let session = session(&fake);
    let args = with(job_args(), &json!({"seconds_per_frame": null}));
    let answer = call_ok(&session, RenderOp::CreateJob, args).await;
    assert_eq!(answer["estimate"]["source"], "render");
    let rows = session.ledger.rows().await.unwrap();
    assert!((rows[0].estimate_credits - 3.5).abs() < 1e-9);
}

#[tokio::test]
async fn frames_are_approved_only_for_jobs_aura_created() {
    let fake = Arc::new(FakeRender::new(TOKEN).with_job(job("web-1", JobState::Rendering, None)));
    let session = session(&fake);
    let args = json!({"job_id": "web-1", "frames": "all"});
    let error = call_err(&session, RenderOp::ApproveFrames, args).await;
    assert!(error.contains("wasn't created through aura"), "{error}");
    assert_eq!(fake.count(ApiCall::ApproveFrames), 0);

    call_ok(&session, RenderOp::CreateJob, job_args()).await;
    let args = json!({"job_id": "job-1", "frames": [1, 2, 3]});
    let answer = call_ok(&session, RenderOp::ApproveFrames, args).await;
    assert_eq!(answer["approved"], "job-1");
    assert_eq!(fake.count(ApiCall::ApproveFrames), 1);
    let bad = json!({"job_id": "job-1", "frames": "some"});
    assert!(call_err(&session, RenderOp::ApproveFrames, bad)
        .await
        .contains("`frames`"));
}

#[tokio::test]
async fn the_watchdog_cancels_an_aura_job_past_one_and_a_half_times_the_job_limit() {
    let fake =
        Arc::new(FakeRender::new(TOKEN).with_job(job("web-1", JobState::Rendering, Some(900.0))));
    let session = session(&fake);
    call_ok(&session, RenderOp::CreateJob, job_args()).await;
    fake.set_cost("job-1", 30.0);
    let answer = call_ok(&session, RenderOp::JobStatus, json!({"job_id": "job-1"})).await;
    assert!(
        answer.get("watchdog").is_none(),
        "30 is under 37.5: {answer}"
    );
    assert_eq!(fake.count(ApiCall::CancelJob), 0);

    fake.set_cost("job-1", 40.0);
    let answer = call_ok(&session, RenderOp::JobStatus, json!({"job_id": "job-1"})).await;
    let note = answer["watchdog"].as_str().unwrap();
    assert!(note.contains("cancelled by the watchdog"), "{note}");
    assert_eq!(fake.job_state("job-1"), Some(JobState::Cancelled));
    let rows = session.ledger.rows().await.unwrap();
    assert!(rows[0].cancelled_by_watchdog);
    assert_eq!(rows[0].cost_credits, Some(40.0));

    let listed = call_ok(&session, RenderOp::ListJobs, json!({})).await;
    assert!(
        listed.get("watchdog").is_none(),
        "web jobs and cancelled jobs are left alone"
    );
    assert_eq!(fake.job_state("web-1"), Some(JobState::Rendering));
    assert_eq!(fake.count(ApiCall::CancelJob), 1);
}

#[tokio::test]
async fn without_cancel_the_watchdog_says_to_cancel_in_the_web_app() {
    let fake = Arc::new(FakeRender::new(TOKEN).without(&[ApiCall::CancelJob]));
    let session = session(&fake);
    call_ok(&session, RenderOp::CreateJob, job_args()).await;
    fake.set_cost("job-1", 50.0);
    let answer = call_ok(&session, RenderOp::JobStatus, json!({"job_id": "job-1"})).await;
    let note = answer["watchdog"].as_str().unwrap();
    assert!(note.contains("cancel it in Render's web app"), "{note}");
}

#[tokio::test]
async fn a_reported_cost_above_the_estimate_counts_toward_the_month() {
    let fake = fake();
    let session = session(&fake);
    call_ok(&session, RenderOp::CreateJob, job_args()).await;
    fake.set_cost("job-1", 20.0);
    call_ok(&session, RenderOp::JobStatus, json!({"job_id": "job-1"})).await;
    let account = call_ok(&session, RenderOp::Account, json!({})).await;
    assert_eq!(account["spent_this_month_credits"], 20.0);
}

#[tokio::test]
async fn cancel_is_never_limited_and_says_rendered_frames_are_billed() {
    let fake = Arc::new(FakeRender::new(TOKEN).with_job(job("web-1", JobState::Rendering, None)));
    let session = session(&fake);
    let answer = call_ok(&session, RenderOp::CancelJob, json!({"job_id": "web-1"})).await;
    assert!(answer["note"].as_str().unwrap().contains("still billed"));
    assert_eq!(fake.job_state("web-1"), Some(JobState::Cancelled));
    let error = call_err(&session, RenderOp::CancelJob, json!({"job_id": "../x"})).await;
    assert!(error.contains("must be a Render id"), "{error}");
}
