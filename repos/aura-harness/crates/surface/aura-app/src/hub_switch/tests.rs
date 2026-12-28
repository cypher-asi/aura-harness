//! The make loop against a scripted aura-api: ready after a few steps,
//! failed, refused, unreachable, the overall limit, and each step and
//! transient reason said once.

use std::collections::VecDeque;
use std::time::Duration;

use parking_lot::Mutex;

use super::*;

/// aura-api's cloud hub routes, answering from a script.
#[derive(Default)]
pub(crate) struct Scripted {
    pub(crate) stall: bool,
    /// What `GET /v1/hub` answers.
    pub(crate) row: Mutex<Option<HubRow>>,
    /// `GET /v1/hub` can't be answered.
    pub(crate) down: Mutex<bool>,
    /// What each `POST /v1/hub/cloud` answers, in turn; the last one
    /// repeats.
    pub(crate) steps: Mutex<VecDeque<Result<CloudHubView, StepError>>>,
    /// How often each route was called: `GET /v1/hub`, then the make.
    pub(crate) calls: Mutex<(usize, usize)>,
    /// The hub ids the device tried to enable, and any scripted refusal.
    pub(crate) enabled: Mutex<Vec<String>>,
    pub(crate) denied: Mutex<Option<String>>,
    /// How often the hub was put to sleep.
    pub(crate) sleeps: Mutex<usize>,
    /// No cloud hub was ever asked for: sleeping answers 404.
    pub(crate) never_made: Mutex<bool>,
}

#[async_trait]
impl CloudHubs for Scripted {
    async fn running(&self) -> Result<Option<HubRow>, String> {
        self.calls.lock().0 += 1;
        if *self.down.lock() {
            return Err("aura-api is unreachable".into());
        }
        Ok(self.row.lock().clone())
    }

    async fn make_step(&self) -> Result<CloudHubView, StepError> {
        self.calls.lock().1 += 1;
        if self.stall {
            return std::future::pending().await;
        }
        let mut steps = self.steps.lock();
        if steps.len() > 1 {
            steps.pop_front().unwrap_or_else(|| Err(no_script()))
        } else {
            steps.front().cloned().unwrap_or_else(|| Err(no_script()))
        }
    }

    async fn orchestrate(&self, hub_id: &str) -> Result<(), String> {
        self.enabled.lock().push(hub_id.into());
        self.denied.lock().clone().map_or(Ok(()), Err)
    }

    async fn sleep(&self) -> Result<Option<CloudHubView>, StepError> {
        *self.sleeps.lock() += 1;
        if *self.never_made.lock() {
            return Ok(None);
        }
        Ok(Some(CloudHubView {
            asleep: true,
            ..ready("aura-hub-u1")
        }))
    }
}

fn no_script() -> StepError {
    StepError::Refused("nothing scripted".into())
}

impl Scripted {
    /// aura-api answering `steps` in turn.
    pub(crate) fn answering(steps: Vec<Result<CloudHubView, StepError>>) -> Arc<Self> {
        let scripted = Self::default();
        *scripted.steps.lock() = steps.into();
        Arc::new(scripted)
    }

    /// The switch over this script, polling every millisecond.
    pub(crate) fn switch(self: &Arc<Self>) -> HubSwitch {
        HubSwitch {
            hubs: Arc::clone(self) as Arc<dyn CloudHubs>,
            poll: quick(),
        }
    }

    /// How often the make was asked for.
    pub(crate) fn makes(&self) -> usize {
        self.calls.lock().1
    }
}

/// A poll that never waits more than a millisecond.
pub(crate) fn quick() -> Poll {
    Poll {
        every: Duration::from_millis(1),
        limit: Duration::from_secs(60),
    }
}

/// A status of `state` at `step`, said as `text`.
pub(crate) fn view(state: &str, step: &str, text: &str) -> CloudHubView {
    CloudHubView {
        state: state.into(),
        step: step.into(),
        step_text: text.into(),
        machine: None,
        hub_id: None,
        reason: None,
        asleep: false,
    }
}

/// The status of a hub made on `machine`.
pub(crate) fn ready(machine: &str) -> CloudHubView {
    CloudHubView {
        machine: Some(machine.into()),
        hub_id: Some("h1".into()),
        ..view("ready", "done", "Your cloud hub is up")
    }
}

/// The status of a make that failed for `reason`.
pub(crate) fn failed(reason: &str) -> CloudHubView {
    CloudHubView {
        reason: Some(reason.into()),
        ..view("failed", "checks", "Checking the hub")
    }
}

/// A row of a running cloud hub.
pub(crate) fn running_row() -> HubRow {
    HubRow {
        hub_id: "h1".into(),
        state: "active".into(),
        machine: Some("aura-hub-u1".into()),
    }
}

/// Make through `hubs` with `poll`; what it came to and the lines said.
async fn made(hubs: &Scripted, poll: Poll) -> (Result<Made, String>, Vec<String>) {
    let lines = Mutex::new(Vec::new());
    let on_line = |line: String| lines.lock().push(line);
    let made = make_hub(hubs, poll, &on_line).await;
    (made, lines.into_inner())
}

#[tokio::test]
async fn ready_after_a_few_steps_says_each_step_once() {
    let hubs = Scripted::answering(vec![
        Ok(view("making", "machine", "Making the machine")),
        Ok(view("making", "machine", "Making the machine")),
        Ok(view("making", "build", "Installing the hub")),
        Ok(ready("aura-hub-u1")),
    ]);
    let (made, lines) = made(&hubs, quick()).await;
    let made = made.expect("made");
    assert_eq!(made.machine.as_deref(), Some("aura-hub-u1"));
    assert_eq!(made.describe(), "Your cloud hub is ready on aura-hub-u1.");
    assert_eq!(
        lines,
        [
            "Making the machine",
            "Installing the hub",
            "Your cloud hub is up"
        ]
    );
    assert_eq!(hubs.makes(), 4);
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
}

#[tokio::test]
async fn a_failed_make_says_why() {
    let hubs = Scripted::answering(vec![
        Ok(view("making", "machine", "Making the machine")),
        Ok(failed("the hub's checks failed")),
    ]);
    let (made, lines) = made(&hubs, quick()).await;
    assert_eq!(made, Err("the hub's checks failed".to_string()));
    assert_eq!(lines, ["Making the machine", "Checking the hub"]);
}

#[tokio::test]
async fn a_refusal_ends_the_make_at_once() {
    let hubs = Scripted::answering(vec![Err(StepError::Refused("TOO_MANY_HUBS".into()))]);
    let (made, lines) = made(&hubs, quick()).await;
    assert_eq!(made, Err("TOO_MANY_HUBS".to_string()));
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(hubs.makes(), 1);
}

#[tokio::test]
async fn transient_reasons_are_said_once_each() {
    let retrying = |reason: &str| {
        Ok(CloudHubView {
            reason: Some(reason.into()),
            ..view("making", "running", "Starting the machine")
        })
    };
    let hubs = Scripted::answering(vec![
        retrying("boxd timed out"),
        retrying("boxd timed out"),
        Err(StepError::Unreachable("connection reset".into())),
        retrying("boxd is busy"),
        Ok(ready("aura-hub-u1")),
    ]);
    let (made, lines) = made(&hubs, quick()).await;
    assert!(made.is_ok(), "{made:?}");
    assert_eq!(
        lines,
        [
            "Starting the machine",
            "Retrying: boxd timed out",
            "aura-api couldn't be reached (connection reset); trying again.",
            "Retrying: boxd is busy",
            "Your cloud hub is up",
        ]
    );
}

#[tokio::test]
async fn aura_api_unreachable_too_often_in_a_row_ends_the_make() {
    let hubs = Scripted::answering(vec![Err(StepError::Unreachable("timed out".into()))]);
    let (made, _) = made(&hubs, quick()).await;
    assert_eq!(
        made,
        Err("aura-api couldn't be reached: timed out".to_string())
    );
    assert_eq!(hubs.makes(), MAX_UNREACHABLE as usize);
}

#[tokio::test]
async fn the_overall_limit_ends_a_make_that_never_finishes() {
    let hubs = Scripted::answering(vec![Ok(view("making", "build_wait", "Installing"))]);
    let poll = Poll {
        limit: Duration::ZERO,
        ..quick()
    };
    let (made, lines) = made(&hubs, poll).await;
    let why = made.expect_err("limited");
    assert!(why.contains("wasn't ready within 0 minutes"), "{why}");
    assert_eq!(lines, ["Installing"]);
    assert_eq!(hubs.makes(), 1);
}

#[tokio::test]
async fn a_ready_reply_at_the_deadline_cannot_start_an_access_grant() {
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    let poll = Poll {
        limit: Duration::ZERO,
        ..quick()
    };
    let (result, lines) = made(&hubs, poll).await;
    assert!(result.is_err());
    assert!(lines.is_empty());
    assert_eq!(hubs.makes(), 1);
    assert!(hubs.enabled.lock().is_empty());
}

#[tokio::test]
async fn running_reads_only_a_running_cloud_hub() {
    let hubs = Scripted::answering(Vec::new());
    let switch = hubs.switch();
    assert_eq!(switch.running().await, Ok(None));
    *hubs.row.lock() = Some(HubRow {
        state: "activating".into(),
        ..running_row()
    });
    assert_eq!(switch.running().await, Ok(None));
    *hubs.row.lock() = Some(running_row());
    assert_eq!(switch.running().await, Ok(Some(running_row())));
    *hubs.down.lock() = true;
    assert!(switch.running().await.is_err());
    assert_eq!(hubs.makes(), 0, "reading makes nothing");
}

#[test]
fn refusals_say_what_to_do() {
    let refused = |code: &str, status| aura_hub_client::HubApiError::Refused {
        status,
        code: code.into(),
        message: "no".into(),
        detail: serde_json::Value::Null,
    };
    let said = super::fresh::explain(&refused("TOO_MANY_HUBS", 429));
    assert!(said.contains("try again tomorrow"), "{said}");
    let said = super::fresh::explain(&refused("FRESH_SIGN_IN_REQUIRED", 401));
    assert!(said.contains("aura login"), "{said}");
    let said = super::fresh::explain(&refused("CLOUD_HUBS_UNAVAILABLE", 503));
    assert!(said.contains("right now"), "{said}");
    let said = super::fresh::explain(&refused("HUB_RELEASE_UNAVAILABLE", 503));
    assert!(said.contains("cloud hub release"), "{said}");
    assert!(said.contains("try again later"), "{said}");
    let said = super::fresh::explain(&refused("CLOUD_ORG_SHARED", 409));
    assert!(said.contains("org of their own"), "{said}");
}

#[tokio::test]
async fn sleep_says_whether_the_hub_sleeps() {
    let hubs = Scripted::answering(Vec::new());
    assert_eq!(hubs.switch().sleep().await, Ok(Some(true)));
    assert_eq!(*hubs.sleeps.lock(), 1);
}

#[tokio::test]
async fn sleep_with_no_hub_ever_made_says_there_is_none() {
    let hubs = Scripted::answering(Vec::new());
    *hubs.never_made.lock() = true;
    assert_eq!(hubs.switch().sleep().await, Ok(None));
}

#[tokio::test]
async fn a_refused_grant_never_repeats_activation_or_reports_success() {
    let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
    *hubs.denied.lock() = Some("revoked".into());
    let (made, lines) = made(&hubs, quick()).await;
    assert!(lines.is_empty());
    let why = made.unwrap_err();
    assert!(why.contains("revoked") && why.contains("hub started"));
    assert_eq!(hubs.makes(), 1);
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
}

#[tokio::test]
async fn a_runner_selection_enables_only_an_existing_active_cloud_hub() {
    let hubs = Scripted::answering(Vec::new());
    let switch = hubs.switch();
    for row in [
        None,
        Some(HubRow {
            machine: None,
            ..running_row()
        }),
        Some(HubRow {
            state: "retired".into(),
            ..running_row()
        }),
        Some(HubRow {
            state: "activating".into(),
            ..running_row()
        }),
    ] {
        *hubs.row.lock() = row;
        switch.orchestrate_running().await.unwrap();
        assert!(hubs.enabled.lock().is_empty());
    }
    *hubs.row.lock() = Some(running_row());
    switch.orchestrate_running().await.unwrap();
    assert_eq!(*hubs.enabled.lock(), ["h1"]);
    assert_eq!(hubs.makes(), 0);
}

#[tokio::test]
async fn no_grant_is_requested_for_a_missing_or_sleeping_activation() {
    for view in [
        CloudHubView {
            hub_id: None,
            ..ready("hub")
        },
        CloudHubView {
            asleep: true,
            ..ready("hub")
        },
    ] {
        let hubs = Scripted::answering(vec![Ok(view)]);
        assert!(hubs.switch().make(&|_| {}).await.is_err());
        assert!(hubs.enabled.lock().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn the_deadline_includes_a_hub_request_that_never_replies() {
    let hubs = Scripted {
        stall: true,
        ..Scripted::default()
    };
    let start = tokio::time::Instant::now();
    let (result, _) = made(&hubs, quick()).await;
    assert!(result.unwrap_err().contains("wasn't ready"));
    assert_eq!(start.elapsed(), quick().limit);
    assert_eq!(hubs.makes(), 1);
}
