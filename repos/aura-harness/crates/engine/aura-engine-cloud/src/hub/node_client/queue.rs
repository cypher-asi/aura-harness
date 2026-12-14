//! The node client as the client of the merge queue runner the node
//! hosts (`/v1/queue/*`, `docs/merge-queue-runner.md` §3–4).

use super::NodeClient;
use aura_exec_merge_queue::runner::{
    ActAnswer, ActRequest, DrainRequest, EnqueueAnswer, EnqueueRequest, Handoff, PreshipJob,
    PreshipRequest, RunnerApi, RunnerError, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{LiveEvent, LogChunk, LogQuery, MergeEntry};
use futures_util::StreamExt;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// Longest a restart may take: the old runner gets 30 s to stop before
/// it is aborted, then the new one opens its queue.
const RESTART_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// Longest a start may take: the runner's own limit
/// ([`aura_exec_merge_queue::runner::START_LIMIT`]) and a margin, so the
/// hub doesn't give up on a slow start the node still lets finish.
const START_TIMEOUT: Duration = Duration::from_secs(90);

/// What a node answers a read of a log it doesn't have.
pub const NO_RUN_LOG: &str = "no such run log";
/// What a node answers a read of a pre-ship job it doesn't have.
pub const NO_PRESHIP_JOB: &str = "no such pre-ship job";

fn runner_error(error: &crate::CloudError) -> RunnerError {
    RunnerError(error.to_string())
}

#[async_trait::async_trait]
impl RunnerApi for NodeClient {
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/start", self.base);
        let request = self.http.post(url).json(spec).timeout(START_TIMEOUT);
        self.read("queue start", request)
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let url = format!("{}/v1/queue/entries", self.base);
        self.read("queue enqueue", self.http.post(url).json(request))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        let url = format!("{}/v1/queue/page", self.base);
        let request = self
            .http
            .get(url)
            .query(&[("finished", finished.to_string())]);
        self.read("queue page", request)
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/handoff", self.base);
        let body = Handoff { entries };
        self.read("queue handoff", self.http.post(url).json(&body))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        let url = format!("{}/v1/queue/act", self.base);
        self.read("queue act", self.http.post(url).json(request))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn live(&self) -> Result<mpsc::Receiver<LiveEvent>, RunnerError> {
        self.require_unrestricted()?;
        if self.exec.is_some() {
            return Err(RunnerError(
                "the runner is reached over exec; no live feed".to_string(),
            ));
        }
        let url = crate::hub::turn::ws_url(&self.base, "/v1/queue/live");
        let request =
            crate::hub::turn::ws_request(&url, &self.token()).map_err(|e| runner_error(&e))?;
        let connect = tokio_tungstenite::connect_async(request);
        let socket = match tokio::time::timeout(super::NODE_TIMEOUT, connect).await {
            Ok(Ok((socket, _))) => socket,
            Ok(Err(error)) => return Err(RunnerError(format!("queue live: {error}"))),
            Err(_) => return Err(RunnerError("queue live: no answer in time".to_string())),
        };
        Ok(read_live(socket))
    }

    /// A missing log answers `404` with [`NO_RUN_LOG`]: `None`. A node from
    /// before the call answers a bare `404`: an error.
    async fn log(&self, query: &LogQuery) -> Result<Option<LogChunk>, RunnerError> {
        let url = format!("{}/v1/queue/log", self.base);
        match self
            .read("queue log", self.http.post(url).json(query))
            .await
        {
            Ok(chunk) => Ok(Some(chunk)),
            Err(error) if error.to_string().contains(NO_RUN_LOG) => Ok(None),
            Err(error) => Err(runner_error(&error)),
        }
    }

    async fn release_if_drained(&self) -> Result<RunnerPage, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/release-if-drained", self.base);
        self.read("queue release if drained", self.http.post(url))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/release", self.base);
        self.read("queue release", self.http.post(url))
            .await
            .map_err(|e| runner_error(&e))
    }

    /// A node from before `/v1/queue/drain` answers `404`: an error, and
    /// the hub leaves the runner's build until it next sleeps.
    async fn drain(&self, hold: Duration) -> Result<bool, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/drain", self.base);
        let body = DrainRequest {
            hold_secs: hold.as_secs(),
        };
        self.read("queue drain", self.http.post(url).json(&body))
            .await
            .map_err(|e| runner_error(&e))
    }

    /// A node from before `/v1/queue/preship` answers `404`: an error, and
    /// the ship checks on its own machine.
    async fn preship_start(&self, request: &PreshipRequest) -> Result<PreshipJob, RunnerError> {
        let url = format!("{}/v1/queue/preship", self.base);
        self.read("queue preship", self.http.post(url).json(request))
            .await
            .map_err(|e| runner_error(&e))
    }

    /// A job the node doesn't have answers `404` with
    /// [`NO_PRESHIP_JOB`]: `None`, and the hub asks again.
    async fn preship_status(&self, id: &str) -> Result<Option<PreshipJob>, RunnerError> {
        let url = format!("{}/v1/queue/preship/{id}", self.base);
        match self.read("queue preship job", self.http.get(url)).await {
            Ok(job) => Ok(Some(job)),
            Err(error) if error.to_string().contains(NO_PRESHIP_JOB) => Ok(None),
            Err(error) => Err(runner_error(&error)),
        }
    }

    /// A node from before `/v1/queue/restart` answers `404`: an error, and
    /// the hub starts the runner instead.
    async fn restart(&self) -> Result<RunnerPage, RunnerError> {
        self.require_unrestricted()?;
        let url = format!("{}/v1/queue/restart", self.base);
        let request = self.http.post(url).timeout(RESTART_TIMEOUT);
        self.read("queue restart", request)
            .await
            .map_err(|e| runner_error(&e))
    }
}

/// Events a live socket's reader holds before it waits on the hub.
const LIVE_BUFFER: usize = 256;
/// Longest a live socket may bring no frame at all before the hub gives
/// up on it and opens another: three of the node's pings (every 20 s).
const LIVE_IDLE: Duration = Duration::from_secs(60);

/// The events `socket` brings, on a channel, until it closes, errs,
/// brings nothing (not even a ping) for [`LIVE_IDLE`], or the receiver
/// is dropped. A frame that isn't an event is skipped. A socket whose
/// node stopped sending without closing it would otherwise be followed
/// for ever, and the hub's live view would keep the last run's lines.
fn read_live<S>(socket: S) -> mpsc::Receiver<LiveEvent>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Send
        + Unpin
        + 'static,
{
    let (tx, rx) = mpsc::channel(LIVE_BUFFER);
    tokio::spawn(async move {
        let mut socket = socket;
        loop {
            let message = match tokio::time::timeout(LIVE_IDLE, socket.next()).await {
                Ok(Some(Ok(message))) => message,
                Ok(Some(Err(_)) | None) => return,
                Err(_) => {
                    tracing::debug!("The runner's live feed went silent; opening it again");
                    return;
                }
            };
            let Message::Text(text) = message else {
                continue;
            };
            match serde_json::from_str::<LiveEvent>(&text) {
                Ok(event) => {
                    if tx.send(event).await.is_err() {
                        return;
                    }
                }
                Err(error) => tracing::debug!(%error, "Skipped a live queue frame"),
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{EntryId, LiveKind};

    #[tokio::test]
    async fn the_live_socket_s_events_come_in_order_and_other_frames_are_skipped() {
        let event = LiveEvent {
            id: EntryId::new("q3"),
            branch: "aura/x".to_string(),
            head: "abc".to_string(),
            at: chrono::Utc::now(),
            kind: LiveKind::Ended { passed: true },
        };
        let text = serde_json::to_string(&event).unwrap_or_default();
        let frames = vec![
            Ok(Message::Ping(Vec::new().into())),
            Ok(Message::Text("not an event".into())),
            Ok(Message::Text(text.into())),
        ];
        let mut events = read_live(futures_util::stream::iter(frames));
        assert_eq!(events.recv().await, Some(event));
        assert_eq!(events.recv().await, None, "ends with the socket");
    }

    #[tokio::test(start_paused = true)]
    async fn a_live_socket_that_brings_nothing_for_a_minute_ends() {
        let silent = futures_util::stream::pending::<
            Result<Message, tokio_tungstenite::tungstenite::Error>,
        >();
        let mut events = read_live(silent);
        let ended = tokio::time::timeout(LIVE_IDLE * 2, events.recv()).await;
        assert_eq!(ended, Ok(None), "given up on, so the hub opens another");
    }

    #[tokio::test(start_paused = true)]
    async fn pings_keep_a_quiet_live_socket_open() {
        let pings = futures_util::stream::unfold(0u32, |sent| async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            Some((Ok(Message::Ping(Vec::new().into())), sent + 1))
        });
        let mut events = read_live(Box::pin(pings));
        let waited = tokio::time::timeout(LIVE_IDLE * 5, events.recv()).await;
        assert!(waited.is_err(), "still open after five minutes of pings");
    }
}
