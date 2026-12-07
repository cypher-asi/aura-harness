//! Word of channel members stopped on a plan or credit limit only the
//! user can lift: one alert per account and limit window, at once.
//!
//! The first member a limit stops opens a hold ([`PlanHolds::join`]).
//! At that moment the channel gets a post the user reads, naming the
//! account, the members, when the limit resets and what lifts it sooner,
//! and the channel's coordinator gets a harness notice, so it can act on
//! its next turn. Members the same limit stops later join the hold
//! quietly. A limit the coordinator can fix itself (another account of
//! the plan has room) is not one of these ([`super::troubles`]).
//!
//! ## Invariants
//!
//! - One hold per channel, account set and limit window ([`HoldKey`]),
//!   and one alert per hold: its opening. A member already in it, or
//!   joining it, tells nobody.
//! - A hold whose error names a reset lasts until then, whoever leaves
//!   it: the account stays spent ([`PlanHolds::take_reset`]). One naming
//!   no reset (a credit limit) ends once a model call of one of its
//!   members works ([`PlanHolds::worked`]).
//! - Signing in or linking an account doesn't end a hold: a member held
//!   again on the same account in the same window is no news.
//! - A hold that ends drops its notice if that still waits in the
//!   coordinator's queue (its topic, [`HoldKey::topic`]), and says so in
//!   the coordinator's chat; the channel isn't posted to again, since
//!   the members carry on by themselves.
//! - A member that owes no report is not held, but it is listed as
//!   stopped: the account is spent either way, and the next work sent to
//!   it would stop the same way.

use crate::event_loop::channels::post_note;
use crate::event_loop::notices::Notice;
use crate::event_loop::recover::{account, reset_in};
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use std::collections::HashMap;
use std::sync::Mutex;
use tracing::{info, warn};

/// What makes a hold: the channel, the accounts its error names (sorted;
/// none when it names none) and the limit's window (`weekly`), if named.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct HoldKey {
    pub(crate) channel_id: String,
    pub(crate) accounts: Vec<String>,
    pub(crate) window: Option<String>,
}

impl HoldKey {
    /// The hold the limit `why` makes in channel `channel_id`.
    pub(crate) fn of(channel_id: &str, why: &str) -> Self {
        let (plain, mut accounts) = account::held_accounts(why);
        accounts.sort();
        Self {
            channel_id: channel_id.to_string(),
            accounts,
            window: window_of(&plain),
        }
    }

    /// The topic of the coordinator's notice of it.
    pub(crate) fn topic(&self) -> String {
        format!(
            "plan-limit:{}:{}:{}",
            self.channel_id,
            self.accounts.join("+"),
            self.window.as_deref().unwrap_or("-")
        )
    }

    /// The accounts as a phrase.
    fn account_phrase(&self) -> String {
        if self.accounts.is_empty() {
            "an account the error doesn't name".to_string()
        } else {
            account::account_text(&self.accounts)
        }
    }

    /// `on <account> (<window> window)`.
    fn on(&self) -> String {
        match &self.window {
            Some(window) => format!("on {} ({window} window)", self.account_phrase()),
            None => format!("on {}", self.account_phrase()),
        }
    }
}

/// A member a hold lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeldMember {
    pub(crate) member: AgentId,
    /// Its code or name
    pub(crate) name: String,
    /// It owes a report, so it is held and carries on at the reset; else
    /// it only stopped
    pub(crate) owes: bool,
}

/// An open hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenHold {
    /// The channel's coordinator, who authors the post and gets the notice
    pub(crate) coordinator: AgentId,
    /// Its members, first stopped first
    pub(crate) members: Vec<HeldMember>,
    /// The first member's reason, which the alert quotes
    pub(crate) why: String,
    /// When the limit resets, in Unix ms; `None` when its error names no
    /// reset
    pub(crate) resets_at: Option<u64>,
}

impl OpenHold {
    fn is_over(&self, now: u64) -> bool {
        self.resets_at.is_some_and(|at| at <= now)
    }

    fn names(&self, owing: bool) -> Vec<&str> {
        (self.members.iter())
            .filter(|held| held.owes == owing)
            .map(|held| held.name.as_str())
            .collect()
    }
}

/// What [`PlanHolds::join`] made of a member stopped on a limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Join {
    /// It opened a hold: tell the channel and its coordinator
    Opened(OpenHold),
    /// It joined an open hold
    Added,
    /// The hold lists it already
    Known,
}

/// The open holds.
#[derive(Debug, Default)]
pub(crate) struct PlanHolds {
    open: Mutex<HashMap<HoldKey, OpenHold>>,
}

impl PlanHolds {
    /// `member`, stopped at `now` (Unix ms) on the limit `why` that makes
    /// hold `key`, in a channel `coordinator` runs: opens the hold, or
    /// joins it while its limit hasn't reset.
    pub(crate) fn join(
        &self,
        key: HoldKey,
        coordinator: AgentId,
        member: HeldMember,
        (why, now): (&str, u64),
    ) -> Join {
        let mut open = lock(&self.open);
        if let Some(hold) = open.get_mut(&key).filter(|hold| !hold.is_over(now)) {
            return match hold.members.iter_mut().find(|h| h.member == member.member) {
                Some(known) => {
                    known.owes |= member.owes;
                    Join::Known
                }
                None => {
                    hold.members.push(member);
                    Join::Added
                }
            };
        }
        let hold = OpenHold {
            coordinator,
            members: vec![member],
            why: why.to_string(),
            resets_at: reset_in(why).map(|wait| now.saturating_add(wait)),
        };
        open.insert(key, hold.clone());
        Join::Opened(hold)
    }

    /// The holds whose limit reset by `now`, taken.
    pub(crate) fn take_reset(&self, now: u64) -> Vec<(HoldKey, OpenHold)> {
        let mut open = lock(&self.open);
        let over: Vec<HoldKey> = (open.iter())
            .filter(|(_, hold)| hold.is_over(now))
            .map(|(key, _)| key.clone())
            .collect();
        (over.into_iter())
            .filter_map(|key| open.remove(&key).map(|hold| (key, hold)))
            .collect()
    }

    /// A model call of `member`'s own worked: it leaves its holds, and
    /// those naming no reset end. Returns the holds that ended.
    pub(crate) fn worked(&self, member: AgentId) -> Vec<(HoldKey, OpenHold)> {
        let mut open = lock(&self.open);
        let mut ended = Vec::new();
        for (key, hold) in open.iter_mut() {
            let before = hold.members.len();
            hold.members.retain(|held| held.member != member);
            if hold.members.len() < before && hold.resets_at.is_none() {
                ended.push(key.clone());
            }
        }
        (ended.into_iter())
            .filter_map(|key| open.remove(&key).map(|hold| (key, hold)))
            .collect()
    }

    /// The open holds of channel `channel_id`.
    #[cfg(test)]
    pub(crate) fn of_channel(&self, channel_id: &str) -> Vec<(HoldKey, OpenHold)> {
        (lock(&self.open).iter())
            .filter(|(key, _)| key.channel_id == channel_id)
            .map(|(key, hold)| (key.clone(), hold.clone()))
            .collect()
    }
}

/// The limit's window its error `why` names: `weekly` of `(weekly
/// window)`.
pub(crate) fn window_of(why: &str) -> Option<String> {
    let (before, _) = why.split_once(" window)")?;
    let (_, window) = before.rsplit_once('(')?;
    let window = window.trim();
    (!window.is_empty()).then(|| window.to_string())
}

/// How long its error `why` says the limit lasts: `6d 9h` of `it resets
/// in 6d 9h.`
pub(crate) fn reset_words(why: &str) -> Option<String> {
    let (plain, _) = account::held_accounts(why);
    let (_, rest) = plain.split_once("resets in ")?;
    let words = rest.split(['.', ';', '(', ',']).next()?.trim();
    (!words.is_empty()).then(|| words.to_string())
}

/// The alert's heading and lines: the channel's post, and the opening of
/// the coordinator's notice.
pub(crate) fn alert_text(key: &HoldKey, hold: &OpenHold) -> String {
    let plan = super::troubles::plan_named(&hold.why);
    let what = if hold.why.to_ascii_lowercase().contains("plan limit") || plan.is_some() {
        "Plan limit reached"
    } else {
        "Usage or credit limit reached"
    };
    let mut lines = vec![format!("{what} {}:", key.on())];
    let (held, stopped) = (hold.names(true), hold.names(false));
    if !held.is_empty() {
        lines.push(format!("- Held: {}", held.join(", ")));
    }
    if !stopped.is_empty() {
        lines.push(format!(
            "- Stopped, no work waiting: {}",
            stopped.join(", ")
        ));
    }
    lines.push(match reset_words(&hold.why) {
        Some(words) if held.is_empty() => format!("- Resets in {words}."),
        Some(words) => {
            format!("- Resets in {words}: their work waits and carries on by itself then.")
        }
        None if held.is_empty() => "- The error names no reset.".to_string(),
        None => "- The error names no reset: they are tried again every 30 minutes.".to_string(),
    });
    lines.push(match plan {
        Some(plan) => format!(
            "- Options: link another {} account, allow zOS credits for them (tell the \
             coordinator), or wait.",
            plan.label()
        ),
        None => "- Options: link another account, add credits, or wait.".to_string(),
    });
    lines.join("\n")
}

/// The harness notice telling the coordinator of a hold just opened.
pub(crate) fn notice(key: &HoldKey, hold: &OpenHold) -> Notice {
    let names: Vec<&str> = hold.members.iter().map(|h| h.name.as_str()).collect();
    let prompt = format!(
        "{}\n\nThe user was just told this in the channel. Only they can lift the limit: don't \
         retry these members before it resets, and don't send them new work meanwhile. If the \
         user allows zOS credits, `manage_members` with `fallback_zos` and `user_approved` \
         lets them go on. Members this limit stops later join this hold without another notice.",
        alert_text(key, hold)
    );
    Notice {
        to: hold.coordinator,
        shown: format!("Plan limit {}: {} held", key.on(), names.join(", ")),
        prompt,
        inbox: None,
        topic: Some(key.topic()),
        urgent: false,
    }
}

/// A channel member stopped on a limit only the user lifts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stopped<'a> {
    pub(crate) member: AgentId,
    /// The limit's error
    pub(crate) why: &'a str,
    /// It owes a report, so it is held
    pub(crate) owes: bool,
}

/// `stopped` was stopped on its limit: open its hold and tell the
/// channel and its coordinator, or join the open one. Nothing for an
/// agent in no channel, or a coordinator.
pub(crate) async fn note(state: &LoopState<'_>, stopped: Stopped<'_>) {
    let hub = &state.hub;
    let Some((channel_id, coordinator, _)) =
        crate::event_loop::inbox::member_channel(hub, stopped.member)
    else {
        return;
    };
    let key = HoldKey::of(&channel_id, stopped.why);
    let member = HeldMember {
        member: stopped.member,
        name: member_name(hub, stopped.member),
        owes: stopped.owes,
    };
    let now = aura_core_types::time::now_ms();
    let holds = &hub.coordinated.plan_holds;
    match holds.join(key.clone(), coordinator, member, (stopped.why, now)) {
        Join::Opened(hold) => alert(state, &key, &hold).await,
        Join::Added => {
            let topic = key.topic();
            info!(member = %stopped.member, %topic, "A member joined an open plan-limit hold");
        }
        Join::Known => {}
    }
}

/// Tell the channel and its coordinator of `hold`, just opened.
async fn alert(state: &LoopState<'_>, key: &HoldKey, hold: &OpenHold) {
    info!(topic = %key.topic(), "A plan limit stopped a channel member; telling the user and the coordinator");
    if state.hub.notices.send(notice(key, hold)).is_err() {
        warn!(to = %hold.coordinator, "The loop is gone; a plan-limit hold was not told");
    }
    let mentions = hold.members.iter().map(|held| held.member).collect();
    let text = alert_text(key, hold);
    post_note(
        &state.hub,
        state.commands,
        &key.channel_id,
        (hold.coordinator, mentions),
        text,
    )
    .await;
}

/// End the holds whose limit reset by `now` (Unix ms).
pub(crate) fn reset_due(hub: &AgentHub, now: u64) {
    for (key, hold) in hub.coordinated.plan_holds.take_reset(now) {
        ended(hub, &key, &hold, "has reset");
    }
}

/// A model call of `member`'s own worked: it leaves its holds.
pub(crate) fn worked(hub: &AgentHub, member: AgentId) {
    for (key, hold) in hub.coordinated.plan_holds.worked(member) {
        ended(hub, &key, &hold, "has room again");
    }
}

/// Tell `hold`'s coordinator it ended, as the limit `how`, dropping its
/// notice if that still waits.
fn ended(hub: &AgentHub, key: &HoldKey, hold: &OpenHold, how: &str) {
    info!(topic = %key.topic(), "A plan-limit hold ended");
    let shown = format!(
        "The limit {} {how}: its members carry on by themselves.",
        key.on()
    );
    let line = Notice {
        topic: Some(key.topic()),
        ..Notice::line(hold.coordinator, shown)
    };
    if hub.notices.send(line).is_err() {
        warn!(to = %hold.coordinator, "The loop is gone; a plan-limit hold's end was not told");
    }
}

/// `member`'s code, else its name, else its id.
pub(crate) fn member_name(hub: &AgentHub, member: AgentId) -> String {
    lock(&hub.registry).find(member).map_or_else(
        || member.to_hex(),
        |found| found.code.clone().unwrap_or_else(|| found.name.clone()),
    )
}

#[cfg(test)]
#[path = "plan_holds_tests.rs"]
mod tests;
