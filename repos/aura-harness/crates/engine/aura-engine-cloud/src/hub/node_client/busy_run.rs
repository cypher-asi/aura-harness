//! Only validated identifiers and known activity codes from a busy reply can reach chat or logs.

use std::fmt;

/// Last busy reply, not a live health check or a diagnosis of the other turn.
#[derive(Debug, Clone, PartialEq)]
pub struct BusyRun {
    run: Option<uuid::Uuid>,
    activity: Option<&'static str>,
}

impl BusyRun {
    pub(super) fn from_answer(answer: &serde_json::Value) -> Self {
        let run = answer["run_id"].as_str().and_then(|id| id.parse().ok());
        let activity = match answer["busy_activity"].as_str() {
            Some("command_error") => Some("run_command reported an error"),
            Some("command_started") => Some("run_command started"),
            Some("command_finished") => Some("run_command finished"),
            Some("tool_error") => Some("a tool reported an error"),
            Some("tool_started") => Some("a tool started"),
            Some("tool_finished") => Some("a tool finished"),
            Some("model_activity") => Some("model activity"),
            _ => None,
        };
        Self { run, activity }
    }
}

impl fmt::Display for BusyRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The node last reported another turn in progress")?;
        if let Some(run) = self.run {
            write!(f, " (run {run})")?;
        }
        f.write_str(".")?;
        if let Some(activity) = self.activity {
            write!(f, " Last observed: {activity}.")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_and_unrecognized_activity_report_only_the_known_run() {
        let id = "c0000000-0000-4000-8000-000000000001";
        for reply in [
            json!({"run_id": id}),
            json!({"run_id": id, "busy_activity": "private output"}),
        ] {
            assert_eq!(
                BusyRun::from_answer(&reply).to_string(),
                format!("The node last reported another turn in progress (run {id}).")
            );
        }
    }
}
