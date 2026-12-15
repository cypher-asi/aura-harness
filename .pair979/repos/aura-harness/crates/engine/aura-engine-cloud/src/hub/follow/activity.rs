//! A connected socket is not evidence that the agent is making progress.
//! Report silence without treating heartbeats or record copies as work.

use super::*;

const REPORT_EVERY: Duration = Duration::from_secs(30);

pub(super) struct Clock {
    last_progress: Instant,
    last_report: Instant,
}

impl Default for Clock {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            last_progress: now,
            last_report: now,
        }
    }
}

impl Clock {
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
        }
    }

    pub(super) async fn show_if_quiet(&mut self, tx: &mpsc::Sender<RemoteEvent>) -> bool {
        let now = Instant::now();
        let Some(status) = self.status_at(now) else {
            return !tx.is_closed();
        };
        self.last_report = now;
        tx.send(RemoteEvent::Status(status)).await.is_ok()
    }

    fn status_at(&self, now: Instant) -> Option<String> {
        let quiet = now.duration_since(self.last_progress);
        (quiet >= REPORT_EVERY && now.duration_since(self.last_report) >= REPORT_EVERY).then(|| {
            format!(
                "Waiting for progress from the cloud turn · no activity for {}s",
                quiet.as_secs()
            )
        })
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
        let (tx, mut rx) = mpsc::channel(8);
        assert!(clock.show_if_quiet(&tx).await);
        assert!(
            matches!(rx.try_recv().unwrap(), RemoteEvent::Status(status) if status.contains("65s"))
        );
        assert!(clock.show_if_quiet(&tx).await);
        assert!(
            rx.try_recv().is_err(),
            "no repeated status until the next interval"
        );
        clock.hear(Some(&Ok(Message::Text(
            r#"{"type":"text_delta","text":"working"}"#.into(),
        ))));
        assert!(clock.status_at(Instant::now()).is_none());
    }
}
