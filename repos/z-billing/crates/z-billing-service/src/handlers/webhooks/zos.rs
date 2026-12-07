//! Telling zos-api when a user's pro status changes.

use z_billing_core::UserId;

use crate::state::AppState;

/// Sync subscription pro status to zos-api.
///
/// Calls zos-api's internal billing endpoint to update the user's
/// `isZeroPro` flag. Any paid tier (Pro/Crusader/Sage) sets it to true,
/// Mortal (or no subscription) sets it to false.
///
/// Fire-and-forget: logs errors but does not fail the webhook handler.
pub(super) fn sync_pro_status_to_zos(state: &AppState, user_id: &UserId, is_pro: bool) {
    let (Some(zos_url), Some(zos_token)) = (
        state.config.zos_api_url.clone(),
        state.config.zos_api_internal_token.clone(),
    ) else {
        return;
    };
    let url = format!("{zos_url}/internal/billing/pro-status-changed");
    let user_id = user_id.to_string();
    tokio::spawn(async move {
        let sent = crate::outbound::client()
            .post(&url)
            .timeout(crate::outbound::OUTBOUND_TIMEOUT)
            .header("x-internal-token", &zos_token)
            .json(&serde_json::json!({ "userId": user_id, "isZeroPro": is_pro }))
            .send()
            .await;
        match sent {
            Ok(resp) if resp.status().is_success() => {
                tracing::info!(user_id = %user_id, is_pro = %is_pro, "Synced pro status to zos-api");
            }
            Ok(resp) => {
                tracing::warn!(user_id = %user_id, status = %resp.status(), "Failed to sync pro status to zos-api");
            }
            Err(err) => {
                tracing::warn!(user_id = %user_id, error = %err, "Failed to sync pro status to zos-api");
            }
        }
    });
}
