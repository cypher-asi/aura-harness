//! A channel coordinator's footer switch, flipped to the cloud on this
//! computer's hub, makes the user's cloud hub when they have none
//! (`docs/aura-in-the-cloud.md` P6a, "The switch"; the work is
//! [`crate::hub_switch`]'s).
//!
//! - **First flip.** aura-api is asked whether the user's cloud hub runs
//!   (at most [`LOOKUP_WITHIN`]). When it does, the coordinator moves as
//!   any agent does. When it doesn't, nothing moves: the switch is put
//!   back and the coordinator's chat shows the offer, with the review's
//!   list read off the loop.
//! - **The flip that confirms.** Within [`CONFIRM_WITHIN`] of the offer,
//!   the coordinator moves, and once its move succeeded a console in its
//!   chat makes the hub, a line per step, then says how it went.
//! - **Flipping back** brings the coordinator home as before and drops
//!   an offer still waiting; a hub already made keeps running for the
//!   user's other channels.
//!
//! ## Invariants
//!
//! - Nothing of the hub is made unless the user flipped again within
//!   [`CONFIRM_WITHIN`] of an offer naming what boxd names then
//!   ([`crate::hub_switch::ShownConfirm`]).
//! - Only a coordinator's flip, on a hub that isn't itself in the cloud,
//!   comes here; every other move is as before.
//! - The hub is made after the coordinator's move, off the loop, and the
//!   coordinator isn't held as moving meanwhile.

use std::collections::HashMap;
use std::time::Instant;

use aura_core_auth::Owner;
use aura_engine_cloud::hub_host::activate::{ActivationStep, Exposure};

use super::*;
use crate::hub_switch::{made_text, offer_text, HubSwitch};

/// How long an offer can be confirmed by flipping again.
pub(super) const CONFIRM_WITHIN: Duration = Duration::from_secs(10 * 60);
/// Longest the first flip waits for aura-api to say whether a hub runs.
pub(super) const LOOKUP_WITHIN: Duration = Duration::from_secs(10);

/// Makes the user's [`HubSwitch`]; tests give one over the fake boxd.
pub(in crate::event_loop) type SwitchMaker =
    Arc<dyn Fn() -> Result<HubSwitch, String> + Send + Sync>;

/// What runs once a move to the cloud ended, told whether it moved.
pub(super) type AfterMove = Box<dyn FnOnce(bool) -> BoxFuture<'static, ()> + Send>;

/// The offers waiting for their confirming flip.
#[derive(Default)]
pub(super) struct HubOffers {
    offers: Mutex<HashMap<AgentId, (Exposure, Instant)>>,
    /// The switch to use instead of the signed-in user's (tests)
    maker: Mutex<Option<SwitchMaker>>,
}

impl HubOffers {
    /// `agent`'s chat showed the offer naming `exposure` now.
    fn offered(&self, agent: AgentId, exposure: Exposure) {
        self.offers.lock().insert(agent, (exposure, Instant::now()));
    }

    /// Take `agent`'s offer, if it is recent enough to confirm.
    fn take(&self, agent: AgentId) -> Option<Exposure> {
        let (exposure, at) = self.offers.lock().remove(&agent)?;
        (at.elapsed() <= CONFIRM_WITHIN).then_some(exposure)
    }

    /// Drop `agent`'s offer; whether one waited.
    fn decline(&self, agent: AgentId) -> bool {
        self.offers.lock().remove(&agent).is_some()
    }

    /// Whether an offer waits for `agent`.
    #[cfg(test)]
    pub(in crate::event_loop) fn waits(&self, agent: AgentId) -> bool {
        self.offers.lock().contains_key(&agent)
    }
}

/// What a coordinator's flip to the cloud does.
pub(super) enum Go {
    /// Nothing moves; the chat says why or shows the offer.
    Stay,
    /// The coordinator moves as any agent does.
    Move,
    /// It moves, then this makes the hub.
    MoveThenMake(AfterMove),
}

/// Whether `agent`'s flips come here: a channel's coordinator, on a hub
/// that isn't itself in the cloud.
pub(super) fn applies(state: &LoopState<'_>, agent: AgentId) -> bool {
    !state.hub.is_cloud_hub()
        && crate::event_loop::channels::is_coordinator_agent(&state.hub, agent)
}

/// The coordinator `agent`'s flip to the cloud.
pub(super) async fn to_cloud(state: &mut LoopState<'_>, agent: AgentId) -> Go {
    let switch = match switch_for(state).await {
        Ok(Some(switch)) => switch,
        Ok(None) => return Go::Move,
        Err(note) => return stay(state, agent, note).await,
    };
    if let Some(shown) = state.cloud.shared.hub_offers.take(agent) {
        return Go::MoveThenMake(after_move(state, agent, switch, shown));
    }
    match tokio::time::timeout(LOOKUP_WITHIN, switch.running()).await {
        Ok(Ok(Some(_))) => Go::Move,
        Ok(Ok(None)) => {
            state.cloud.shared.publish_now();
            offer(state, agent, switch);
            Go::Stay
        }
        Ok(Err(err)) => stay(state, agent, format!("{err}. The coordinator stays here.")).await,
        Err(_) => {
            let note = format!(
                "aura-api didn't say within {} s whether you have a cloud hub. The \
                 coordinator stays here; flip the switch again to retry.",
                LOOKUP_WITHIN.as_secs()
            );
            stay(state, agent, note).await
        }
    }
}

/// The coordinator `agent` flipped back: drop an offer still waiting.
pub(super) async fn declined(state: &LoopState<'_>, agent: AgentId) {
    if state.cloud.shared.hub_offers.decline(agent) {
        system(state, agent, "No cloud hub was made.").await;
    }
}

/// Use `maker` instead of the signed-in user's switch.
#[cfg(test)]
pub(in crate::event_loop) fn use_switch(state: &LoopState<'_>, maker: SwitchMaker) {
    *state.cloud.shared.hub_offers.maker.lock() = Some(maker);
}

/// Whether an offer waits for `agent`.
#[cfg(test)]
pub(in crate::event_loop) fn offer_waits(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.cloud.shared.hub_offers.waits(agent)
}

/// What a confirming flip runs once `agent`'s move ended, `moved` or not.
#[cfg(test)]
pub(in crate::event_loop) async fn after_move_ended(
    state: &LoopState<'_>,
    agent: AgentId,
    (switch, shown): (HubSwitch, Exposure),
    moved: bool,
) {
    after_move(state, agent, switch, shown)(moved).await;
}

/// Put the switch back and say `note` in `agent`'s chat.
async fn stay(state: &LoopState<'_>, agent: AgentId, note: String) -> Go {
    state.cloud.shared.publish_now();
    system(state, agent, note).await;
    Go::Stay
}

/// The user's switch: refused without the zID sign-in cloud needs;
/// `None` signed out with that rule off (development), when the
/// coordinator moves without a hub, as before.
async fn switch_for(state: &LoopState<'_>) -> Result<Option<HubSwitch>, String> {
    let maker = state.cloud.shared.hub_offers.maker.lock().clone();
    if let Some(make) = maker {
        return make().map(Some);
    }
    if let Some(why) = super::connection::zid_refusal(state) {
        return Err(why.to_string());
    }
    if !matches!(state.auth.owner(), Owner::Zid { .. }) {
        return Ok(None);
    }
    let config = tokio::task::spawn_blocking(|| {
        aura_config::CloudConfig::reload().map(crate::integrations::cloud::cloud_config)
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())?;
    HubSwitch::for_user(&config, Arc::clone(&state.auth), cloud_home())
        .map(Some)
        .map_err(|err| err.to_string())
}

/// Survey the org off the loop, then show the offer and keep it.
fn offer(state: &LoopState<'_>, agent: AgentId, switch: HubSwitch) {
    let shared = Arc::clone(&state.cloud.shared);
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let note = match switch.survey().await {
            Ok(exposure) => {
                let text = offer_text(&exposure);
                shared.hub_offers.offered(agent, exposure);
                text
            }
            Err(err) => format!(
                "Your boxd org couldn't be read before making your cloud hub: {err}. Nothing \
                 was made and the coordinator stays here."
            ),
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// What makes the hub once `agent`'s move ended, on a console of its own.
fn after_move(
    state: &LoopState<'_>,
    agent: AgentId,
    switch: HubSwitch,
    shown: Exposure,
) -> AfterMove {
    let ui = AgentUi::new(state.commands.clone(), agent);
    let console = BootConsoleUi::new(ui.clone(), BootKind::CloudHub)
        .about(&state.hub)
        .cause("user");
    Box::new(move |moved| {
        Box::pin(async move {
            if moved {
                make_hub(&switch, &shown, &console).await;
            } else {
                let note = "The coordinator didn't move, so no cloud hub was made. Flip the \
                            switch to the cloud again to retry.";
                ui.send(UiCommand::ShowMessage(MessageData::new(
                    MessageRole::System,
                    note,
                )))
                .await;
            }
        })
    })
}

/// Make the hub `shown` confirmed, each step a line on `console`.
async fn make_hub(switch: &HubSwitch, shown: &Exposure, console: &BootConsoleUi) {
    console.begin().await;
    let (boot, events) = BootReporter::channel();
    let pumped = console.pump(events);
    let made = {
        let on_step = |step: ActivationStep| {
            boot.log(BootStage::CloudHub, false, step.describe());
        };
        let work = boot.run(BootStage::CloudHub, switch.make(shown, &on_step));
        console.within(work).await
    };
    drop(boot);
    let _ = pumped.await;
    let (ok, note) = match made {
        Ok(made) => (true, made_text(&made)),
        Err(err) => (
            false,
            format!(
                "Your cloud hub wasn't made: {err}. The coordinator runs in the cloud all the \
                 same. To try again, flip it back and to the cloud again, or run `aura cloud \
                 activate`."
            ),
        ),
    };
    info!(ok, %note, "cloud hub from the switch");
    console.end(ok, note).await;
}
