//! WebSocket handler for real-time balance updates.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::error::ApiError;
use crate::state::AppState;

const PING_INTERVAL: Duration = Duration::from_secs(30);

/// Query parameters of the balance WebSocket.
#[derive(Debug, Deserialize)]
pub struct WsQuery {
    /// The user's JWT; browsers can't set headers on a WebSocket upgrade.
    pub token: Option<String>,
}

/// Upgrade to a WebSocket that pushes the user's balance when it changes.
pub async fn ws_balance(
    State(state): State<Arc<AppState>>,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, ApiError> {
    let token = query.token.ok_or(ApiError::Unauthorized)?;

    // Validate JWT and extract user ID
    let claims = crate::auth::validate_jwt(&token, &state)
        .await
        .map_err(|_| ApiError::Unauthorized)?;

    let user_id = claims.user_id().ok_or(ApiError::Unauthorized)?.to_string();

    let rx = state.balance_tx.subscribe();

    Ok(ws.on_upgrade(|socket| handle_ws(socket, rx, user_id)))
}

async fn handle_ws(mut socket: WebSocket, mut rx: broadcast::Receiver<String>, user_id: String) {
    let mut ping_interval = tokio::time::interval(PING_INTERVAL);

    loop {
        tokio::select! {
            result = rx.recv() => {
                match result {
                    Ok(msg) => {
                        if !is_for_user(&msg, &user_id) {
                            continue;
                        }
                        if socket.send(Message::Text(msg)).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!(skipped = n, "WebSocket client lagged, skipped events");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            result = socket.recv() => {
                match result {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            _ = ping_interval.tick() => {
                if socket.send(Message::Ping(vec![])).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// Whether a broadcast message is about `user_id`. A message that isn't
/// JSON with a `userId` goes to nobody.
fn is_for_user(message: &str, user_id: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(message)
        .ok()
        .and_then(|v| {
            v.get("userId")
                .and_then(|id| id.as_str())
                .map(|id| id == user_id)
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::is_for_user;

    #[test]
    fn only_the_users_own_messages_pass() {
        let message = r#"{"type":"balance.updated","userId":"u1","balanceCents":5}"#;
        assert!(is_for_user(message, "u1"));
        assert!(!is_for_user(message, "u2"));
        assert!(!is_for_user("not json", "u1"));
        assert!(!is_for_user(r#"{"type":"x"}"#, "u1"));
    }
}
