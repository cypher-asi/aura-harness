//! "Renew cloud hub access" (a channel coordinator's right-click menu in
//! the desktop app, `/cloud renew-hub`): this device renews its user's
//! cloud hub's grant ([`crate::hub_renew`]), so a hub granted before Aura's
//! GitHub App moved to aura-api gets GitHub tokens again.

use super::*;

/// Renew the user's cloud hub's access from this device, saying how it
/// went on `agent`'s chat. A cloud hub never renews itself: a device does,
/// with the user's own sign-in.
pub(super) async fn handle(state: &mut LoopState<'_>, agent: AgentId) {
    if crate::hub_access::client().is_some() {
        let note = "This is the cloud hub; renew its access from the Aura app on your computer.";
        system(state, agent, note).await;
        return;
    }
    let auth = Arc::clone(&state.auth);
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let renewed = crate::hub_renew::renew_signed_in(&auth).await;
        let note = crate::hub_renew::describe(&renewed);
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}
