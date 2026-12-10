//! The terminal WebSocket upgrade (`local-shell` builds only).

use axum::{
    extract::{ws::WebSocketUpgrade, State},
    http::StatusCode,
    response::IntoResponse,
};
use tracing::warn;

use super::super::handlers::run_ws;
use super::super::RouterState;
use crate::inbound_console;

pub(super) async fn terminal_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<RouterState>,
) -> axum::response::Response {
    let Some(permit) = run_ws::try_acquire_ws_slot(&state.ws_slots) else {
        warn!(
            cap = run_ws::MAX_WS_CONNS_PER_NODE,
            "Refusing /ws/terminal upgrade: WS connection cap reached"
        );
        inbound_console::ws_rejection_line(
            "upgrade.terminal",
            "slot_full",
            Some(&format!("cap={}", run_ws::MAX_WS_CONNS_PER_NODE)),
        );
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    ws.on_upgrade(move |socket| async move {
        // `permit` is moved into the per-socket task so the slot
        // is only released when the socket task actually exits.
        super::super::terminal_ws::handle_terminal_ws(socket).await;
        drop(permit);
    })
    .into_response()
}
