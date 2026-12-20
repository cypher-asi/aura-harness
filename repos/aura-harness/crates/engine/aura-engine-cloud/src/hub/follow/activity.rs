//! A connected socket is not evidence that the agent is making progress.
//! Report silence without treating heartbeats or record copies as work.

use super::*;
use futures_util::{
    future::{BoxFuture, Fuse},
    FutureExt,
};

const REPORT_EVERY: Duration = Duration::from_secs(30);

pub(super) struct Clock<'a> {
    probe: Fuse<BoxFuture<'a, Option<String>>>,
    last_progress: Instant,
    last_report: Instant,
}

impl Default for Clock<'_> {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            probe: Fuse::terminated(),
            last_progress: now,
            last_report: now,
        }
    }
}

impl<'a> Clock<'a> {
    pub(super) fn hear(
        &mut self,
        frame: Option<&Result<Message, tokio_tungstenite::tungstenite::Error>>,
    ) {
        let Some(Ok(Message::Text(text))) = frame else {
            return;
        };
        let Some(event) = serde_json::from_str::<OutboundMessage>(text)
            .ok()
            .and_then(map_outbound)
        else {
            return;
        };
        if matches!(
            event,
            RemoteEvent::Text(_)
                | RemoteEvent::Thinking(_)
                | RemoteEvent::ToolStart { .. }
                | RemoteEvent::ToolInput { .. }
                | RemoteEvent::ToolOutput { .. }
                | RemoteEvent::ToolResult { .. }
                | RemoteEvent::ModelCallEnd
                | RemoteEvent::ModelCall(_)
        ) {
            self.last_progress = Instant::now();
            self.probe = Fuse::terminated();
        }
    }

    // Keep the probe across heartbeats, but discard it on real progress.
    pub(super) fn check_if_quiet(&mut self, node: &'a NodeClient, run_id: &'a str) {
        let now = Instant::now();
        if let Some(status) = self.status_at(now) {
            self.last_report = now;
            self.probe = async move {
                let check = tokio::time::timeout(Duration::from_secs(4), node.run_alive(run_id));
                let state = match check.await {
                    Ok(Ok(false)) => return None,
                    Ok(Ok(true)) => "Cloud turn still active",
                    _ => "Could not verify cloud turn status",
                };
                Some(format!("{state} · {status}"))
            }
            .boxed()
            .fuse();
        }
    }

    /// Pending between checks. Only confirmed absence returns None.
    pub(super) async fn result(&mut self) -> Option<String> {
        (&mut self.probe).await
    }

    fn status_at(&self, now: Instant) -> Option<String> {
        let quiet = now.duration_since(self.last_progress);
        (quiet >= REPORT_EVERY && now.duration_since(self.last_report) >= REPORT_EVERY)
            .then(|| format!("no activity for {}s", quiet.as_secs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn silence_is_visible_but_heartbeats_do_not_count_as_progress() {
        let mut clock = Clock::default();
        let before = Instant::now() - Duration::from_secs(65);
        clock.last_progress = before;
        clock.last_report = before;
        clock.hear(Some(&Ok(Message::Ping(Vec::new().into()))));
        let now = Instant::now();
        assert!(clock.status_at(now).unwrap().contains("65s"));
        clock.last_report = now;
        assert!(clock.status_at(now).is_none());
        clock.hear(Some(&Ok(Message::Text(
            r#"{"type":"text_delta","text":"working"}"#.into(),
        ))));
        assert!(clock.status_at(Instant::now()).is_none());
    }
}
