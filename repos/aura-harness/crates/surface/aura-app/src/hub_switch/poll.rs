//! The make loop: ask aura-api to carry on making the cloud hub until it
//! is ready or failed, a line for each new step and transient reason.

use std::collections::HashSet;
use tokio::time::Instant;

use super::{CloudHubView, CloudHubs, Poll, StepError};

/// Most calls in a row that may fail to reach aura-api before the make
/// gives up.
pub const MAX_UNREACHABLE: u32 = 3;

/// The cloud hub aura-api made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// Its boxd machine.
    pub machine: Option<String>,
    /// Its `hubs` row.
    pub hub_id: Option<String>,
}

impl Made {
    /// What to say once it is made.
    #[must_use]
    pub fn describe(&self) -> String {
        match &self.machine {
            Some(machine) => format!("Your cloud hub is ready on {machine}."),
            None => "Your cloud hub is ready.".to_string(),
        }
    }
}

/// What the loop said already, so each line is said once.
#[derive(Default)]
struct Said {
    step: Option<String>,
    reasons: HashSet<String>,
}

impl Said {
    /// The lines `view` brings that weren't said yet.
    fn news(&mut self, view: &CloudHubView) -> Vec<String> {
        let mut lines = Vec::new();
        let step = if view.step_text.is_empty() {
            view.step.clone()
        } else {
            view.step_text.clone()
        };
        if !step.is_empty() && self.step.as_deref() != Some(step.as_str()) {
            lines.push(step.clone());
            self.step = Some(step);
        }
        if !view.is_failed() {
            if let Some(reason) = view.reason.as_deref().filter(|r| !r.is_empty()) {
                if self.reasons.insert(reason.to_string()) {
                    lines.push(format!("Retrying: {reason}"));
                }
            }
        }
        lines
    }

    /// The line for a call that didn't reach aura-api, if new.
    fn unreachable(&mut self, why: &str) -> Option<String> {
        self.reasons
            .insert(why.to_string())
            .then(|| format!("aura-api couldn't be reached ({why}); trying again."))
    }
}

/// Only the final, awake hub can receive access. A failed grant must
/// neither repeat the make nor announce success.
async fn confirm_access(hubs: &dyn CloudHubs, view: &CloudHubView) -> Result<(), String> {
    let id = view
        .hub_id
        .as_deref()
        .filter(|id| !id.is_empty() && !view.asleep)
        .ok_or("Aura could not identify an awake cloud hub")?;
    hubs.orchestrate(id).await.map_err(|why| {
        format!("The hub started but Aura could not enable cloud orchestration. {why}")
    })
}

/// Ask `hubs` to make the user's cloud hub every `poll.every` until it is
/// ready or failed, at most `poll.limit` in all, telling `on_line` each
/// new step and transient reason.
///
/// # Errors
/// Activation failed, access could not be confirmed, aura-api was unreachable
/// [`MAX_UNREACHABLE`] times in a row, or the time limit elapsed.
pub async fn make_hub(
    hubs: &dyn CloudHubs,
    poll: Poll,
    on_line: &(dyn Fn(String) + Send + Sync),
) -> Result<Made, String> {
    // Include in-flight requests and the final access grant. A deadline
    // checked only between polls cannot stop a request with no reply.
    let deadline = Instant::now() + poll.limit;
    tokio::time::timeout_at(deadline, poll_hub(hubs, poll, deadline, on_line))
        .await
        .map_err(|_| timed_out(poll))?
}

fn timed_out(poll: Poll) -> String {
    format!(
        "The cloud hub wasn't ready within {} minutes. Aura can resume setup on your next request.",
        poll.limit.as_secs() / 60
    )
}

async fn poll_hub(
    hubs: &dyn CloudHubs,
    poll: Poll,
    deadline: Instant,
    on_line: &(dyn Fn(String) + Send + Sync),
) -> Result<Made, String> {
    let mut said = Said::default();
    let mut unreachable = 0;
    loop {
        match hubs.make_step().await {
            Ok(view) => {
                unreachable = 0;
                let ready = view.is_ready();
                if ready {
                    if Instant::now() >= deadline {
                        return Err(timed_out(poll));
                    }
                    confirm_access(hubs, &view).await?;
                }
                said.news(&view).into_iter().for_each(on_line);
                if ready {
                    return Ok(Made {
                        machine: view.machine,
                        hub_id: view.hub_id,
                    });
                }
                if view.is_failed() {
                    return Err(view
                        .reason
                        .unwrap_or_else(|| "aura-api gave no reason".to_string()));
                }
            }
            Err(StepError::Refused(why)) => return Err(why),
            Err(StepError::Unreachable(why)) => {
                unreachable += 1;
                if unreachable >= MAX_UNREACHABLE {
                    return Err(format!("aura-api couldn't be reached: {why}"));
                }
                if let Some(line) = said.unreachable(&why) {
                    on_line(line);
                }
            }
        }
        tokio::time::sleep(poll.every).await;
        // The sleep and outer timeout can both be ready on the same tick.
        // Check before issuing another POST even if Tokio polls us first.
        if Instant::now() >= deadline {
            return Err(timed_out(poll));
        }
    }
}
