//! A channel coordinator's footer switch, flipped on this computer's hub,
//! moves the user's cloud hub with it (`docs/aura-in-the-cloud.md` P6a,
//! "The switch"; the work is [`crate::hub_switch`]'s, the hub aura-api's).
//!
//! - **A flip to the cloud.** Signed out, it is refused as any move to
//!   the cloud is. Else aura-api is asked whether the user's cloud hub
<<<<<<< HEAD
//!   runs (at most [`LOOKUP_WITHIN`]). When it does, the coordinator moves
//!   as any agent does, and aura-api is asked once, quietly, to refresh
//!   the hub (a key rotation or a newer build, when one is due) and to
//!   renew its grant (the scopes it lacks, `hub:github`). When it doesn't, the coordinator moves all the
//!   same, and once the move ended, moved or not, a console in its chat
//!   makes the hub through aura-api, a line per step, then says how it
//!   went.
//! - **Flipping back** brings the coordinator home as before; a hub made
//!   keeps running for the user's other channels.
=======
//!   runs (at most [`LOOKUP_WITHIN`]), the coordinator moves as any
//!   agent does, and once the move ended, moved or not, a console in its
//!   chat has aura-api make the hub run the cloud build this computer's
//!   hub gives its machines: made when there is none, refreshed onto that
//!   build when it runs another, woken when it sleeps, at once when it
//!   runs that build already. A line per step, then how it went.
//! - **A flip home.** The coordinator comes home as before; once no other
//!   coordinator of this hub runs in the cloud, aura-api puts the cloud
//!   hub to sleep until a coordinator moves to the cloud again.
>>>>>>> origin/main
//!
//! ## Invariants
//!
//! - The cloud hub runs the members' build: the record they fetch it by
//!   ([`CloudHub::hub_build_source`]), never a build of its own.
//! - No boxd key on this computer is needed or used for the hub, and
//!   nothing runs on the hub's machine from here.
//! - Only a coordinator's flip, on a hub that isn't itself in the cloud,
//!   comes here; every other move is as before.
//! - The hub is made after the coordinator's move, off the loop, and the
//!   coordinator isn't held as moving meanwhile. Putting it to sleep is
//!   off the loop too, and a failure there only logs.

use aura_core_auth::Owner;

use super::*;
use crate::hub_switch::{build_source_of, CloudBuildSource, HubSwitch};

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
    /// The cloud build to name instead of the connected hub's (tests,
    /// which connect none)
    #[cfg(test)]
    build: Mutex<Option<Result<CloudBuildSource, String>>>,
}

/// What a coordinator's flip to the cloud does.
pub(super) enum Go {
    /// Nothing moves; the chat says why.
    Stay,
    /// The coordinator moves as any agent does.
    Move,
    /// It moves, then this makes (or refreshes, or wakes) the hub.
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
<<<<<<< HEAD
        Ok(Ok(Some(_))) => {
            let auth = Arc::clone(&state.auth);
            Go::MoveThenMake(refresh_after_move(switch, auth))
        }
        Ok(Ok(None)) => Go::MoveThenMake(after_move(state, agent, switch)),
=======
        Ok(Ok(_)) => Go::MoveThenMake(after_move(state, agent, switch)),
>>>>>>> origin/main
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

<<<<<<< HEAD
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
=======
/// The coordinator `agent`'s flip home: once no other coordinator of
/// this hub runs in the cloud, the user's cloud hub is put to sleep, off
/// the loop, and the chat says so.
pub(super) fn to_local(state: &LoopState<'_>, agent: AgentId) {
    if other_cloud_coordinator(state, agent) {
        return;
    }
    let Ok(Some(switch)) = switch_for(state) else {
        return;
    };
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        match switch.sleep().await {
            Ok(true) => {
                info!("put the cloud hub to sleep: no coordinator runs in the cloud");
                ui.send(UiCommand::ShowMessage(MessageData::new(
                    MessageRole::System,
                    HUB_SLEEPS,
                )))
                .await;
            }
            Ok(false) => info!("the cloud hub is being made or refreshed; it stays awake"),
            Err(why) => warn!(%why, "putting the cloud hub to sleep failed; it stays awake"),
        }
    });
>>>>>>> origin/main
}

/// What the chat says once the cloud hub sleeps.
pub(in crate::event_loop) const HUB_SLEEPS: &str =
    "No coordinator runs in the cloud now, so your cloud hub \
     sleeps until a coordinator moves to the cloud again.";

/// Whether a coordinator other than `agent` runs on a cloud machine of
/// this hub.
fn other_cloud_coordinator(state: &LoopState<'_>, agent: AgentId) -> bool {
    let Some(hub) = state.cloud.hub() else {
        return false;
    };
    hub.placed().into_iter().any(|(placed, _)| {
        AgentId::from_hex(&placed).is_ok_and(|other| {
            other != agent && crate::event_loop::channels::is_coordinator_agent(&state.hub, other)
        })
    })
}

/// The cloud build this hub gives its machines, which the cloud hub runs
/// too.
async fn build_source(shared: &Shared) -> Result<CloudBuildSource, String> {
    #[cfg(test)]
    if let Some(build) = shared.hub_switch.build.lock().clone() {
        return build;
    }
    let hub = shared.hub.lock().clone().ok_or_else(|| {
        "cloud isn't connected on this computer, so it gives its machines no cloud build"
            .to_string()
    })?;
    hub.hub_build_source()
        .await
        .map(|cached| build_source_of(&cached))
}

/// Name `build` instead of the connected hub's cloud build.
#[cfg(test)]
pub(in crate::event_loop) fn use_build(
    state: &LoopState<'_>,
    build: Result<CloudBuildSource, String>,
) {
    *state.cloud.shared.hub_switch.build.lock() = Some(build);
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
    let shared = Arc::clone(&state.cloud.shared);
    Box::new(move |moved| {
        Box::pin(async move { make_hub(&switch, &shared, &console, moved).await })
    })
}

/// Make the hub run this hub's cloud build through aura-api, each new
/// step a line on `console`; `moved` says whether the coordinator runs in
/// the cloud now.
async fn make_hub(switch: &HubSwitch, shared: &Shared, console: &BootConsoleUi, moved: bool) {
    console.begin().await;
    let (boot, events) = BootReporter::channel();
    let pumped = console.pump(events);
    if !moved {
        boot.log(BootStage::CloudHub, false, STAYS_HERE);
    }
    let made = {
        let on_line = |line: String| boot.log(BootStage::CloudHub, false, line);
        let work = async {
            let build = build_source(shared)
                .await
                .map_err(|why| format!("there is no cloud build for it to run ({why})"))?;
            on_line(format!(
                "Your cloud hub runs aura {}, the build your members run.",
                build.build
            ));
            switch.make(&build, &on_line).await
        };
        console.within(boot.run(BootStage::CloudHub, work)).await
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
