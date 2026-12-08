//! Cron parsing and the validation of process input.

use super::{ProcessError, MAX_PROCESS_NAME_LEN, MAX_PROCESS_PROMPT_BYTES};
use aura_core_workflows::CronSchedule;
use chrono::{DateTime, Utc};

/// Validate a cron expression (5, 6, or 7 fields; UTC semantics).
///
/// # Errors
/// Returns [`ProcessError::InvalidCron`] when the expression does not
/// parse.
pub fn validate_cron(expr: &str) -> Result<CronSchedule, ProcessError> {
    CronSchedule::process(expr).map_err(ProcessError::InvalidCron)
}

/// Compute the next fire time (UTC) strictly after `after`.
///
/// # Errors
/// Returns [`ProcessError::InvalidCron`] when the expression does not
/// parse.
pub fn next_run_after(
    expr: &str,
    after: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, ProcessError> {
    let schedule = validate_cron(expr)?;
    Ok(schedule
        .next_after_second(after.timestamp())
        .and_then(|second| DateTime::from_timestamp(second, 0)))
}

pub(super) fn validate_name(name: &str) -> Result<(), ProcessError> {
    if name.trim().is_empty() {
        return Err(ProcessError::InvalidName("name must not be empty".into()));
    }
    if name.len() > MAX_PROCESS_NAME_LEN {
        return Err(ProcessError::InvalidName(format!(
            "name exceeds {MAX_PROCESS_NAME_LEN} characters"
        )));
    }
    Ok(())
}

pub(super) fn validate_prompt(prompt: &str) -> Result<(), ProcessError> {
    if prompt.trim().is_empty() {
        return Err(ProcessError::InvalidPrompt(
            "prompt must not be empty".into(),
        ));
    }
    if prompt.len() > MAX_PROCESS_PROMPT_BYTES {
        return Err(ProcessError::InvalidPrompt(format!(
            "prompt exceeds {MAX_PROCESS_PROMPT_BYTES} bytes"
        )));
    }
    Ok(())
}
