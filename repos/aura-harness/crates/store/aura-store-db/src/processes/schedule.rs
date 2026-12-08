//! Cron parsing and the validation of process input.

use super::{ProcessError, MAX_PROCESS_NAME_LEN, MAX_PROCESS_PROMPT_BYTES};
use chrono::{DateTime, Utc};
use std::str::FromStr;

/// Normalize a persisted cron expression: the parser expects a
/// seconds field: standard 5-field expressions get `0 ` prepended so
/// `*/5 * * * *` means "every 5 minutes at second 0". 6/7-field
/// expressions pass through unchanged.
fn normalize_cron(expr: &str) -> String {
    let fields = expr.split_whitespace().count();
    if fields == 5 {
        format!("0 {}", expr.trim())
    } else {
        expr.trim().to_string()
    }
}

/// Validate a cron expression (5, 6, or 7 fields; UTC semantics).
///
/// # Errors
/// Returns [`ProcessError::InvalidCron`] when the expression does not
/// parse.
pub fn validate_cron(expr: &str) -> Result<jiff_cron::Schedule, ProcessError> {
    if expr.trim().is_empty() {
        return Err(ProcessError::InvalidCron(
            "cron expression must not be empty".into(),
        ));
    }
    jiff_cron::Schedule::from_str(&normalize_cron(expr))
        .map_err(|e| ProcessError::InvalidCron(e.to_string()))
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
    // Cron fires on whole seconds. Keeping the floor second preserves the
    // strictly-after bound even when the caller supplied a fractional second.
    let Ok(timestamp) = jiff_cron::jiff::Timestamp::from_second(after.timestamp()) else {
        return Ok(None);
    };
    let utc = timestamp.to_zoned(jiff_cron::jiff::tz::TimeZone::UTC);
    Ok(schedule
        .after(utc)
        .next()
        .and_then(|next| DateTime::from_timestamp(next.timestamp().as_second(), 0)))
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

#[cfg(test)]
mod cron_compatibility {
    use super::*;

    #[test]
    fn persisted_expressions_keep_their_utc_fire_times() {
        let cases = [
            // Five fields imply second zero. Sunday is 1, and both day
            // fields must match (not the Unix cron OR rule).
            (
                "0 8 1 * 1",
                "2026-03-01T08:00:00Z",
                Some("2026-11-01T08:00:00Z"),
            ),
            (
                "5,35 */10 8-9 ? * MON-FRI",
                "2026-03-06T09:50:35.123Z",
                Some("2026-03-09T08:00:05Z"),
            ),
            (
                "* * * * * *",
                "2026-03-06T09:50:35.999Z",
                Some("2026-03-06T09:50:36Z"),
            ),
            (
                "0 0 0 29 FEB * 2028",
                "2026-03-06T00:00:00Z",
                Some("2028-02-29T00:00:00Z"),
            ),
            ("0 0 0 29 FEB * 2028", "2028-02-29T00:00:00Z", None),
            (
                "@hourly",
                "2026-03-06T09:50:35Z",
                Some("2026-03-06T10:00:00Z"),
            ),
        ];
        for (expr, after, expected) in cases {
            assert_eq!(
                next_run_after(expr, after.parse().unwrap()).unwrap(),
                expected.map(|s| s.parse().unwrap()),
                "{expr} after {after}"
            );
        }
    }
}
