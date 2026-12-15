//! The tools that spend or change jobs, the guardrail in front of them
//! and the watchdog behind them.

use super::args;
use super::{RenderOp, RenderSession};
use crate::render_network::api::{ApiCall, Job, JobRequest};
use crate::render_network::estimate::Estimate;
use crate::render_network::RenderError;
use serde_json::{json, Value};
use tracing::{info, warn};

/// `request`'s estimate: Render's when the backend can ask for one and
/// it gives one, else Render's formula worked out here.
pub(super) async fn estimate_for(
    session: &RenderSession,
    request: &JobRequest,
    seconds_per_frame: Option<f64>,
    ob_score: Option<f64>,
) -> Result<Estimate, RenderError> {
    if session.api.supports(ApiCall::Estimate) && !request.scene_id.is_empty() {
        if let Some(credits) = session.api.estimate(&session.token, request).await? {
            return Ok(Estimate::from_render(Some(credits)));
        }
    }
    Ok(Estimate::local(
        &session.limits,
        request,
        seconds_per_frame,
        ob_score,
    ))
}

/// Submit a job: arguments, then the job's shape against the limits,
/// then, under the ledger's lock, its estimate against the per-job and
/// month limits and the balance. Only then is it sent, and recorded.
pub(super) async fn create_job(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::CreateJob);
    let request = args::job_request(&tool, args, true)?;
    let seconds = args::optional_positive(&tool, args, "seconds_per_frame")?;
    let ob_score = args::optional_positive(&tool, args, "ob_score")?;
    session.limits.check_request(&tool, &request)?;
    let mut ledger = session.ledger.lock().await?;
    let spent = ledger.month_total();
    let estimate = estimate_for(session, &request, seconds, ob_score).await?;
    let balance = session.api.account(&session.token).await?.balance_credits;
    let credits = session
        .limits
        .check_cost(&tool, estimate.credits, spent, balance)?;
    let job = session.api.create_job(&session.token, &request).await?;
    info!(
        job_id = %job.id,
        agent = %session.agent,
        estimate_credits = credits,
        frames = request.frames.count(),
        tier = request.tier.name(),
        "Render Network job created"
    );
    let saved = match ledger.record(&job.id, &session.agent, credits).await {
        Ok(()) => "saved".to_string(),
        Err(error) => format!("not saved: {error}"),
    };
    Ok(json!({
        "job": job,
        "estimate": estimate,
        "spent_this_month_credits": spent + credits,
        "max_credits_per_month": session.limits.max_credits_per_month,
        "ledger": saved,
        "next": "follow it with render_network_job_status; finished frames wait for approval \
                 (render_network_approve_frames) unless auto_approve was set",
    }))
}

/// Approve frames of a job aura created. Jobs made elsewhere are
/// approved in Render's web app.
pub(super) async fn approve_frames(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::ApproveFrames);
    let job_id = args::id(&tool, args, "job_id")?;
    let frames = args::frame_selection(&tool, args)?;
    let ledger = session.ledger.lock().await?;
    if ledger.row(&job_id).is_none() {
        return Err(RenderError::limit(
            &tool,
            format!(
                "job {job_id} wasn't created through aura, so its spend isn't tracked here; \
                 approve its frames in Render's web app"
            ),
        ));
    }
    session
        .api
        .approve_frames(&session.token, &job_id, &frames)
        .await?;
    drop(ledger);
    info!(job_id = %job_id, agent = %session.agent, "Render Network frames approved");
    Ok(json!({"approved": job_id, "frames": frames}))
}

/// Cancel a job. Never limited: cancelling only stops spending.
pub(super) async fn cancel_job(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::CancelJob);
    let job_id = args::id(&tool, args, "job_id")?;
    session.api.cancel_job(&session.token, &job_id).await?;
    info!(job_id = %job_id, agent = %session.agent, "Render Network job cancelled");
    Ok(json!({
        "cancelled": job_id,
        "note": "frames already rendered are still billed",
    }))
}

/// The watchdog: note `job`'s reported cost in the ledger, and cancel
/// it when aura created it, it is still running and its cost passed
/// [`crate::render_network::SpendLimits::watchdog_credits`]. What it did
/// or couldn't do, if anything; it never fails the read that fed it.
pub(super) async fn watch(session: &RenderSession, job: &Job) -> Option<String> {
    let cost = job.cost_credits.filter(|c| c.is_finite())?;
    let mut ledger = match session.ledger.lock().await {
        Ok(ledger) => ledger,
        Err(error) => return Some(format!("the watchdog couldn't check this job: {error}")),
    };
    let row = ledger.row(&job.id)?.clone();
    if let Err(error) = ledger.set_cost(&job.id, cost).await {
        warn!(job_id = %job.id, %error, "Could not save a Render job's cost");
    }
    let limit = session.limits.watchdog_credits();
    if cost <= limit || !job.state.is_active() || row.cancelled_by_watchdog {
        return None;
    }
    let past =
        format!("reported cost {cost:.2} credits passed {limit:.2} (1.5x max_credits_per_job)");
    if !session.api.supports(ApiCall::CancelJob) {
        return Some(format!("{past}; cancel it in Render's web app"));
    }
    if let Err(error) = session.api.cancel_job(&session.token, &job.id).await {
        return Some(format!("{past}, and cancelling it failed: {error}"));
    }
    warn!(job_id = %job.id, cost, limit, "Render Network job cancelled by the watchdog");
    if let Err(error) = ledger.mark_cancelled(&job.id).await {
        warn!(job_id = %job.id, %error, "Could not save a watchdog cancel");
    }
    Some(format!("cancelled by the watchdog: {past}"))
}
