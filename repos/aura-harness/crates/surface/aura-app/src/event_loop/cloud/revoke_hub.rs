//! `/cloud revoke-hub confirm` in the app (`docs/cloud-isolation.md` I9):
//! the device revokes its user's cloud hub ([`crate::hub_revoke`]).

use super::*;

/// How far ahead the zID token is renewed before the revoke.
const TOKEN_MARGIN_SECS: i64 = 60;

/// Revoke the user's cloud hub from this device, saying how it went on
/// `agent`'s chat. A cloud hub never revokes itself: the device does.
pub(super) async fn handle(state: &mut LoopState<'_>, agent: AgentId) {
    if crate::hub_access::client().is_some() {
        let note = "This is the cloud hub; revoke it from one of your devices.";
        system(state, agent, note).await;
        return;
    }
    let zid = match state.auth.zid_access_token(TOKEN_MARGIN_SECS).await {
        Ok(Some(token)) => token.to_string(),
        Ok(None) | Err(_) => {
            let note = "Sign in with zID first: revoking the hub needs your own sign-in.";
            system(state, agent, note).await;
            return;
        }
    };
    let provider = state.cloud.hub().map(|hub| hub.fleet().provider());
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let origin = aura_config::aura_api_env::aura_api_origin();
        let note = match aura_hub_client::DeviceApi::new(&origin, aura_hub_client::TIMEOUT) {
            Ok(device) => match crate::hub_revoke::revoke(&device, &zid, provider.as_deref()).await
            {
                Ok(revoked) => crate::hub_revoke::describe(&revoked),
                Err(error) => format!("Could not revoke the hub: {error}"),
            },
            Err(error) => format!("Could not revoke the hub: {error}"),
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}
