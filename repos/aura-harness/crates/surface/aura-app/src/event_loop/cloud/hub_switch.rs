//! Desktop coordinator placement and hub activation share a single progress
//! report. Only a coordinator placed in the cloud needs its hub. The API
//! can create, resume or wake it in one call, with no discovery preflight.
//! A repeat selection wakes the saved coordinator before rechecking its hub.
//! Bringing the last coordinator home puts the hub to sleep.

use aura_core_auth::Owner;

use super::*;
use crate::hub_switch::HubSwitch;

/// Makes the user's [`HubSwitch`]; tests give one over a scripted
/// aura-api.
pub(in crate::event_loop) type SwitchMaker =
    Arc<dyn Fn() -> Result<HubSwitch, String> + Send + Sync>;

/// The switch's hooks for tests.
#[derive(Default)]
pub(super) struct SwitchHooks {
    /// The switch to use instead of the signed-in user's (tests)
    maker: Mutex<Option<SwitchMaker>>,
    /// Refuse a signed-out user as cloud does with `AURA_CLOUD_REQUIRE_ZID`
    /// on, which unit tests otherwise turn off
    #[cfg(test)]
    require_zid: std::sync::atomic::AtomicBool,
}

/// Whether `agent`'s flips come here: a channel's coordinator, on a hub
/// that isn't itself in the cloud.
pub(super) fn applies(state: &LoopState<'_>, agent: AgentId) -> bool {
    !state.hub.is_cloud_hub()
        && crate::event_loop::channels::is_coordinator_agent(&state.hub, agent)
}

/// The coordinator `agent`'s flip home: once no other coordinator of
/// this hub runs in the cloud, the user's cloud hub is put to sleep, off
/// the loop, and the chat says so.
pub(super) fn to_local(state: &LoopState<'_>, agent: AgentId) {
    if !applies(state, agent) || cloud_coordinator_remains(state, agent) {
        return;
    }
    let Ok(Some(switch)) = switch_for(state) else {
        return;
    };
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        match switch.sleep().await {
            Ok(Some(true)) => {
                info!("put the cloud hub to sleep: no coordinator runs in the cloud");
                ui.send(UiCommand::ShowMessage(MessageData::new(
                    MessageRole::System,
                    HUB_SLEEPS,
                )))
                .await;
            }
            Ok(Some(false)) => info!("the cloud hub is being made or refreshed; it stays awake"),
            Ok(None) => tracing::debug!("no cloud hub to put to sleep: none was ever made"),
            Err(why) => warn!(%why, "putting the cloud hub to sleep failed; it stays awake"),
        }
    });
}

/// What the chat says once the cloud hub sleeps.
pub(in crate::event_loop) const HUB_SLEEPS: &str =
    "No coordinator runs in the cloud now, so your cloud hub \
     sleeps until a coordinator moves to the cloud again.";

/// Read authoritative placements, including saved ones while disconnected.
/// A coordinator moving to the cloud may not have a placement yet. When
/// several come home together the loop frees the last one before checking.
fn cloud_coordinator_remains(state: &LoopState<'_>, returning: AgentId) -> bool {
    let mut candidates =
        publish::marked_agents(state.cloud.hub().as_ref(), &state.cloud.shared, None);
    candidates.extend(
        state
            .cloud
            .shared
            .moving
            .lock()
            .iter()
            .copied()
            .filter(|id| *id != returning),
    );
    candidates
        .into_iter()
        .any(|id| crate::event_loop::channels::is_coordinator_agent(&state.hub, id))
}

/// Use `maker` instead of the signed-in user's switch.
#[cfg(test)]
pub(in crate::event_loop) fn use_switch(state: &LoopState<'_>, maker: SwitchMaker) {
    *state.cloud.shared.hub_switch.maker.lock() = Some(maker);
}

/// Refuse a signed-out user's flip, as cloud does with
/// `AURA_CLOUD_REQUIRE_ZID` on.
#[cfg(test)]
pub(in crate::event_loop) fn require_zid(state: &LoopState<'_>) {
    state
        .cloud
        .shared
        .hub_switch
        .require_zid
        .store(true, Ordering::SeqCst);
}

/// Why a signed-out user's flip is refused, if it is.
fn refusal(state: &LoopState<'_>) -> Option<&'static str> {
    #[cfg(test)]
    if state
        .cloud
        .shared
        .hub_switch
        .require_zid
        .load(Ordering::SeqCst)
    {
        let config = aura_config::CloudConfig {
            require_zid: true,
            ..aura_config::CloudConfig::defaults()
        };
        return aura_engine_cloud::zid_gate::zid_refusal(&config, &state.auth.owner());
    }
    super::connection::zid_refusal(state)
}

/// The user's switch: refused without the ZID sign-in cloud needs;
/// `None` signed out with that rule off (development), when the
/// coordinator moves without a hub, as before.
pub(super) fn switch_for(state: &LoopState<'_>) -> Result<Option<HubSwitch>, String> {
    if let Some(why) = refusal(state) {
        return Err(why.to_string());
    }
    let maker = state.cloud.shared.hub_switch.maker.lock().clone();
    if let Some(make) = maker {
        return make().map(Some);
    }
    if !matches!(state.auth.owner(), Owner::Zid { .. }) {
        return Ok(None);
    }
    Ok(Some(HubSwitch::for_user(Arc::clone(&state.auth))))
}

/// The agent is already in the cloud. Report a grant or service failure
/// separately from the placement, so a retry can leave the VM alone.
pub(super) async fn finish(
    switch: Option<HubSwitch>,
    console: &BootConsoleUi,
    placement: String,
    mark: MoveMark,
    agents: &AgentHub,
) {
    let Some(switch) = switch else {
        console.end(true, placement).await;
        return;
    };
    let checking = mark.checking_hub();
    let changed =
        "The coordinator was archived, its machine changed, or its node is no longer ready.";
    if !checking.still_placed(agents) {
        console.end(false, changed.into()).await;
        return;
    }
    let made = console
        .report(async |boot| {
            let stage = BootStage::CloudHub;
            let on_line = |line: String| {
                boot.waiting(stage, &line, Some(switch.poll.limit));
                boot.log(stage, false, line);
            };
            let make = boot.wait(
                stage,
                "Waiting for the hub service",
                Some(switch.poll.limit),
                switch.make(&on_line),
            );
            boot.run(stage, make).await
        })
        .await;
    if !checking.still_placed(agents) {
        console.end(false, changed.into()).await;
        return;
    }
    let ok = made.is_ok();
    let note = match made {
        Ok(hub) => format!("{placement} {}", hub.describe()),
        Err(why) => format!(
            "{placement} Cloud hub activation failed. {why}. Select Cloud again to retry the hub."
        ),
    };
    info!(ok, "cloud hub activation finished");
    console.end(ok, note).await;
}
