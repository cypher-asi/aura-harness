//! Watch the work ahead of a queued prompt. Only its progress is shown:
//! its reply and terminal events must not complete the queued request.

use super::super::outbound::map_outbound;
use super::super::turn::{connect_run, NodeSocket};
use super::*;
use aura_core_protocol::OutboundMessage;
use futures_util::StreamExt;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
pub(super) struct Watch {
    run: String,
    socket: Option<NodeSocket>,
    activity: String,
    heard: Option<Instant>,
    completed: std::collections::HashSet<String>,
    failed: usize,
}

impl Watch {
    pub(super) async fn wait(
        &mut self,
        node: &NodeClient,
        run: &str,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
        deadline: Instant,
    ) -> CloudResult<()> {
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(stopped(node, "cancelled")),
            () = tx.closed() => Err(stopped(node, "no longer watched")),
            () = tokio::time::sleep_until(deadline) => Err(CloudError::Timeout {
                op: "wait for the turn under way on its machine",
                after: BUSY_LIMIT,
            }),
            result = self.observe(node, run, tx) => result,
        }
    }

    async fn observe(
        &mut self,
        node: &NodeClient,
        run: &str,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> CloudResult<()> {
        if self.run != run {
            *self = Self {
                run: run.into(),
                heard: Some(Instant::now()),
                ..Self::default()
            };
        }
        if self.socket.is_none() {
            // Never let the progress connection delay the next busy check.
            self.socket = tokio::time::timeout(BUSY_RETRY, connect_run(node, run))
                .await
                .ok()
                .and_then(Result::ok);
        }
        let next = tokio::time::sleep(BUSY_RETRY);
        tokio::pin!(next);
        loop {
            tokio::select! {
                () = &mut next => break,
                frame = async {
                    match self.socket.as_mut() {
                        Some(socket) => socket.next().await,
                        None => std::future::pending().await,
                    }
                } => {
                    match frame {
                        Some(Ok(Message::Text(text))) => self.note(&text),
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                        _ => self.socket = None,
                    }
                }
            }
        }
        tx.send(RemoteEvent::Status(self.status()))
            .await
            .map_err(|_| stopped(node, "no longer watched"))
    }

    fn note(&mut self, text: &str) {
        let Some(event) = serde_json::from_str::<OutboundMessage>(text)
            .ok()
            .and_then(map_outbound)
        else {
            return;
        };
        self.activity = match event {
            RemoteEvent::Thinking(_) => "reasoning".into(),
            RemoteEvent::Text(_) => "writing its reply".into(),
            RemoteEvent::ToolStart { name, .. } => format!("running {name}"),
            RemoteEvent::ToolOutput { chunk, .. } => format!("output: {}", excerpt(&chunk)),
            RemoteEvent::ToolResult {
                id,
                result,
                is_error,
            } => {
                if self.completed.insert(id) {
                    self.failed += usize::from(is_error);
                }
                if is_error {
                    format!("last error: {}", excerpt(&result))
                } else {
                    "tool completed".into()
                }
            }
            RemoteEvent::Status(status) | RemoteEvent::Warning(status) => excerpt(&status),
            RemoteEvent::Done(_) => "turn completed; starting queued work".into(),
            RemoteEvent::Failed(error) => format!("turn failed: {}", excerpt(&error)),
            _ => return,
        };
        self.heard = Some(Instant::now());
    }

    fn status(&self) -> String {
        let detail = if self.activity.is_empty() {
            "live progress unavailable"
        } else {
            &self.activity
        };
        let quiet = self.heard.map_or(0, |heard| heard.elapsed().as_secs());
        format!(
            "{WAITING} · {detail} · {} tools, {} failed · no new progress {quiet}s",
            self.completed.len(),
            self.failed
        )
    }
}

fn excerpt(text: &str) -> String {
    text.chars()
        .take(160)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}
