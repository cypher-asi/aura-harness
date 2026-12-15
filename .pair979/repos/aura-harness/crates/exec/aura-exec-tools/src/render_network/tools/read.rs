//! The tools that only read: account, scenes, jobs and estimates.
//! Reading a job aura created also feeds the watchdog
//! ([`super::spend::watch`]).

use super::args;
use super::spend::{estimate_for, watch};
use super::{RenderOp, RenderSession};
use crate::render_network::RenderError;
use serde_json::{json, Value};

/// Items a list returns when the call doesn't say.
const DEFAULT_LIST_ITEMS: u32 = 20;
/// Most items a list returns.
const MAX_LIST_ITEMS: u32 = 100;

fn list_limit(tool: &str, args: &Value) -> Result<usize, RenderError> {
    let asked = args::optional_u32(tool, args, "limit")?.unwrap_or(DEFAULT_LIST_ITEMS);
    Ok(usize::try_from(asked.clamp(1, MAX_LIST_ITEMS)).unwrap_or(1))
}

/// `d***@example.com`: enough to recognize the account by.
fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((user, domain)) => {
            let first: String = user.chars().take(1).collect();
            format!("{first}***@{domain}")
        }
        None => "***".to_string(),
    }
}

pub(super) async fn account(session: &RenderSession) -> Result<Value, RenderError> {
    let account = session.api.account(&session.token).await?;
    let spent = session.ledger.lock().await?.month_total();
    Ok(json!({
        "id": account.id,
        "email": account.email.as_deref().map(mask_email),
        "balance_credits": account.balance_credits,
        "month": session.ledger.month(),
        "spent_this_month_credits": spent,
        "max_credits_per_month": session.limits.max_credits_per_month,
        "max_credits_per_job": session.limits.max_credits_per_job,
    }))
}

pub(super) async fn list_scenes(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let limit = list_limit(&RenderSession::tool(RenderOp::ListScenes), args)?;
    let scenes = session.api.list_scenes(&session.token).await?;
    let total = scenes.len();
    let shown: Vec<_> = scenes.into_iter().take(limit).collect();
    Ok(json!({"scenes": shown, "shown": shown.len(), "total": total}))
}

pub(super) async fn list_jobs(session: &RenderSession, args: &Value) -> Result<Value, RenderError> {
    let limit = list_limit(&RenderSession::tool(RenderOp::ListJobs), args)?;
    let jobs = session.api.list_jobs(&session.token).await?;
    let total = jobs.len();
    let mut watchdog = Vec::new();
    for job in &jobs {
        if let Some(note) = watch(session, job).await {
            watchdog.push(json!({"job_id": job.id, "note": note}));
        }
    }
    let shown: Vec<_> = jobs.into_iter().take(limit).collect();
    let mut answer = json!({"jobs": shown, "shown": shown.len(), "total": total});
    if !watchdog.is_empty() {
        answer["watchdog"] = Value::Array(watchdog);
    }
    Ok(answer)
}

pub(super) async fn job_status(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::JobStatus);
    let job_id = args::id(&tool, args, "job_id")?;
    let job = session.api.job(&session.token, &job_id).await?;
    let note = watch(session, &job).await;
    let created_by_aura = match session.ledger.lock().await {
        Ok(ledger) => Some(ledger.row(&job.id).is_some()),
        Err(_) => None,
    };
    let mut answer = json!({"job": job, "created_by_aura": created_by_aura});
    if let Some(note) = note {
        answer["watchdog"] = Value::String(note);
    }
    Ok(answer)
}

pub(super) async fn estimate(session: &RenderSession, args: &Value) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::Estimate);
    let request = args::job_request(&tool, args, false)?;
    let seconds = args::optional_positive(&tool, args, "seconds_per_frame")?;
    let ob_score = args::optional_positive(&tool, args, "ob_score")?;
    let limits = &session.limits;
    let shape = limits.check_request(&tool, &request).err();
    let estimate = estimate_for(session, &request, seconds, ob_score).await?;
    let spent = session.ledger.lock().await?.month_total();
    let fits = estimate.credits.map(|credits| {
        shape.is_none()
            && credits <= limits.max_credits_per_job
            && spent + credits <= limits.max_credits_per_month
    });
    Ok(json!({
        "estimate": estimate,
        "frames": request.frames.count(),
        "tier": request.tier,
        "within_limits": fits,
        "refused_because": shape.map(|e| e.to_string()),
        "spent_this_month_credits": spent,
        "max_credits_per_job": limits.max_credits_per_job,
        "max_credits_per_month": limits.max_credits_per_month,
        "note": "an estimate, not a quote: the final price follows the actual render time",
    }))
}
