//! A channel coordinator's footer switch, flipped to the cloud on this
//! computer's hub, makes the user's cloud hub when they have none
//! (`docs/aura-in-the-cloud.md` P6a, "The switch"; the work is
//! [`crate::hub_switch`]'s, the hub aura-api's).
//!
//! - **A flip to the cloud.** Signed out, it is refused as any move to
//!   the cloud is. Else aura-api is asked whether the user's cloud hub
//!   runs (at most [`LOOKUP_WITHIN`]). When it does, the coordinator moves
//!   as any agent does, and aura-api is asked once, quietly, to refresh
//!   the hub (a key rotation or a newer build, when one is due) and to
//!   renew its grant (the scopes it lacks, `hub:github`). When it doesn't, the coordinator moves all the
//!   same, and once the move ended, moved or not, a console in its chat
//!   makes the hub through aura-api, a line per step, then says how it
//!   went.
//! - **Flipping back** brings the coordinator home as before; a hub made
//!   keeps running for the user's other channels.
//!
//! ## Invariants
//!
//! - No boxd key on this computer is needed or used for the hub, and
//!   nothing runs on the hub's machine from here.
//! - Only a coordinator's flip, on a hub that isn't itself in the cloud,
//!   comes here; every other move is as before.
//! - The hub is made after the coordinator's move, off the loop, and the
//!   coordinator isn't held as moving meanwhile.

use aura_core_auth::Owner;

use super::*;
use crate::hub_switch::HubSwitch;

/// Longest a flip waits for aura-api to say whether a hub runs.
pub(super) const LOOKUP_WITHIN: Duration = Duration::from_secs(10);

/// Makes the user's [`HubSwitch`]; tests give one over a scripted
/// aura-api.
pub(in crate::event_loop) type SwitchMaker =
    Arc<dyn Fn() -> Result<HubSwitch, String> + Send + Sync>;

/// What runs once a move to the cloud ended, told whether it moved.
pub(super) type AfterMove = Box<dyn FnOnce(bool) -> BoxFuture<'static, ()> + Send>;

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

/// What a coordinator's flip to the cloud does.
pub(super) enum Go {
    /// Nothing moves; the chat says why.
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
    let switch = match switch_for(state) {
        Ok(Some(switch)) => switch,
        Ok(None) => return Go::Move,
        Err(note) => return stay(state, agent, note).await,
    };
    match tokio::time::timeout(LOOKUP_WITHIN, switch.running()).await {
        Ok(Ok(Some(_))) => {
            let auth = Arc::clone(&state.auth);
            Go::MoveThenMake(refresh_after_move(switch, auth))
        }
        Ok(Ok(None)) => Go::MoveThenMake(after_move(state, agent, switch)),
        Ok(Err(err)) => {
            let note = format!(
                "aura-api couldn't say whether you have a cloud hub: {err}. The coordinator \
                 stays here."
            );
            stay(state, agent, note).await
        }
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

/// What runs once a coordinator moved while the user's hub runs: one
/// quiet `POST /v1/hub/cloud`, which rotates the hub's key or installs a
/// newer build when one is due (aura-api decides) and otherwise changes
/// nothing, and a renewal of the hub's grant with the user's sign-in, which
/// gives a hub granted before Aura's GitHub App moved to aura-api its
/// GitHub access ([`super::renew_hub::quietly`]). Nothing is shown in the
/// chat: a refresh that stops leaves the hub running as it was, and is
/// logged.
fn refresh_after_move(switch: HubSwitch, auth: Arc<aura_auth::AuthManager>) -> AfterMove {
    Box::new(move |_moved| {
        Box::pin(async move {
            super::renew_hub::quietly(&auth).await;
            refresh(&switch).await;
        })
    })
}

async fn refresh(switch: &HubSwitch) {
    let on_line = |line: String| info!(%line, "refreshing your cloud hub");
    if let Err(why) = switch.make(&on_line).await {
        warn!(%why, "refreshing your cloud hub stopped; it runs as before");
    }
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

/// What a flip makes the hub with once `agent`'s move ended, `moved` or
/// not.
#[cfg(test)]
pub(in crate::event_loop) async fn after_move_ended(
    state: &LoopState<'_>,
    agent: AgentId,
    switch: HubSwitch,
    moved: bool,
) {
    after_move(state, agent, switch)(moved).await;
}

/// Put the switch back and say `note` in `agent`'s chat.
async fn stay(state: &LoopState<'_>, agent: AgentId, note: String) -> Go {
    state.cloud.shared.publish_now();
    system(state, agent, note).await;
    Go::Stay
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

/// The user's switch: refused without the zID sign-in cloud needs;
/// `None` signed out with that rule off (development), when the
/// coordinator moves without a hub, as before.
fn switch_for(state: &LoopState<'_>) -> Result<Option<HubSwitch>, String> {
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

/// What makes the hub once `agent`'s move ended, on a console of its own.
fn after_move(state: &LoopState<'_>, agent: AgentId, switch: HubSwitch) -> AfterMove {
    let ui = AgentUi::new(state.commands.clone(), agent);
    let console = BootConsoleUi::new(ui, BootKind::CloudHub)
        .about(&state.hub)
        .cause("user");
    Box::new(move |moved| Box::pin(async move { make_hub(&switch, &console, moved).await }))
}

/// Make the hub through aura-api, each new step a line on `console`;
/// `moved` says whether the coordinator runs in the cloud now.
async fn make_hub(switch: &HubSwitch, console: &BootConsoleUi, moved: bool) {
    console.begin().await;
    let (boot, events) = BootReporter::channel();
    let pumped = console.pump(events);
    if !moved {
        boot.log(BootStage::CloudHub, false, STAYS_HERE);
    }
    let made = {
        let on_line = |line: String| boot.log(BootStage::CloudHub, false, line);
        let work = boot.run(BootStage::CloudHub, switch.make(&on_line));
        console.within(work).await
    };
    drop(boot);
    let _ = pumped.await;
    let ok = made.is_ok();
    let note = made_note(&made, moved);
    info!(ok, %note, "cloud hub from the switch");
    console.end(ok, note).await;
}

/// The line a make after a failed move begins with.
const STAYS_HERE: &str =
    "The coordinator didn't move to the cloud and stays here; making your cloud hub all the same.";

/// What the console ends with.
fn made_note(made: &Result<crate::hub_switch::Made, String>, moved: bool) -> String {
    let coordinator = if moved {
        "The coordinator runs in the cloud."
    } else {
        "The coordinator stays here; flip its switch to the cloud again to move it."
    };
    match made {
        Ok(made) => format!("{} {coordinator}", made.describe()),
        Err(why) => format!(
            "Your cloud hub wasn't made: {why}. {coordinator} To try again, flip the switch to \
             the cloud again, or run `aura cloud activate`."
        ),
    }
}
