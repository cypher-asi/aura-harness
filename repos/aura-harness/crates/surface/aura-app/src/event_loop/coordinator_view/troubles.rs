//! What a channel hears when a member is held on trouble that no retry
//! ends by itself: a plan or credit limit, or a refused sign-in
//! ([`crate::event_loop::recover::hold_turn`]). A hold with a cap ends in
//! a give-up its coordinator hears anyway, so it gets nothing here.
//!
//! Each hold is read once ([`diagnose`]). The coordinator hears of what
//! it can fix: a cloud member held on a plan's limit while another
//! account of that plan has room here. Limits are per account, so its
//! turn ran without that account: it started before the account was
//! linked, or its machine couldn't be given it. A retry starts a turn
//! with every account linked, its machine's secrets read again; held
//! again after one, `cloud_replace` gives it a machine that can reach
//! them. A cloud member refused its sign-in is the coordinator's too:
//! its machine may hold a token from before a refresh or a sign-in, and
//! `refresh_sign_in` ([`super::sign_in`]) sets every machine's again.
//! What only the user can fix (every account spent, credits, a local
//! sign-in, an account a sign-in fix found refused) is posted in the
//! channel instead, which runs no model; a plan or credit limit of those
//! goes to [`super::plan_holds`], which tells the channel and the
//! coordinator at once, once per account and limit window.
//!
//! ## Invariants
//!
//! - A member is told of once until it goes on: a model call of its own
//!   works, or its coordinator retries it ([`Troubles::cleared`]). A
//!   plan-limit hold comes back each time another agent's call lets it
//!   go; that tells nothing new, so a coordinator's own calls can't wake
//!   it again through its members.
//! - Only a member that owes a report is told of here: nothing else waits
//!   on one that doesn't.
//! - Lines wait per coordinator and per channel, and go out together
//!   once the first waited [`GATHER`]: the loop wakes for them
//!   ([`Troubles::due`]).
//! - The coordinator's notice is the one thing here that starts a turn.

use crate::event_loop::channels::post_note;
use crate::event_loop::notices::Notice;
use crate::event_loop::recover::{account, Trouble};
use crate::event_loop::subagents::lock;
use crate::event_loop::LoopState;
use aura_core_auth::{PlanAccount, ProviderKind};
use aura_core_types::AgentId;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::{info, warn};

/// How long a held member's line waits for others: a restart or an
/// update holds many members within seconds, and they make one notice.
pub(crate) const GATHER: Duration = Duration::from_secs(15);
/// Most characters of a hold's reason a line quotes.
const WHY_CHARS: usize = 160;
/// Most members a notice's chat line names.
const NAMED: usize = 8;

/// Who hears of a held member.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Hearer {
    /// Its coordinator, which can fix the hold: in a notice
    Coordinator(AgentId),
    /// Its channel, by id, in a post its coordinator authors: only the
    /// user can fix the hold
    Channel(String, AgentId),
}

/// A held member's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) member: AgentId,
    /// Its code or name
    pub(crate) name: String,
    /// What holds it, and what fixes that
    pub(crate) text: String,
    /// The plan accounts its hold names ([`account::held_accounts`]);
    /// none when the error names none
    pub(crate) accounts: Vec<String>,
}

/// The held members told of, and the lines waiting to go out.
#[derive(Debug, Default)]
pub(crate) struct Troubles {
    inner: Mutex<Inner>,
    /// Wakes [`Self::due`] when a hearer's first line waits
    wake: Notify,
}

#[derive(Debug, Default)]
struct Inner {
    /// Members told of since they last went on
    told: HashSet<AgentId>,
    /// The lines waiting for each hearer, since the first of them
    waiting: HashMap<Hearer, (Instant, Vec<Line>)>,
}

impl Troubles {
    /// Whether `member` was told of since it last went on.
    #[cfg(test)]
    pub(crate) fn told(&self, member: AgentId) -> bool {
        lock(&self.inner).told.contains(&member)
    }

    /// Note `member` as told of, its hold told elsewhere
    /// ([`super::plan_holds`]): it goes on as one told here does.
    pub(crate) fn mark_told(&self, member: AgentId) {
        lock(&self.inner).told.insert(member);
    }

    /// Wait `line` for `hearer` from `now`, unless its member was told
    /// of. Returns whether it waits.
    pub(crate) fn tell(&self, hearer: Hearer, line: Line, now: Instant) -> bool {
        let mut inner = lock(&self.inner);
        if !inner.told.insert(line.member) {
            return false;
        }
        let (_, lines) = (inner.waiting).entry(hearer).or_insert_with(|| {
            self.wake.notify_one();
            (now, Vec::new())
        });
        lines.push(line);
        true
    }

    /// Resolves once a hearer's lines waited [`GATHER`]. The loop then
    /// sends them ([`flush_due`]).
    pub(crate) async fn due(&self) {
        loop {
            let first = (lock(&self.inner).waiting.values())
                .map(|(since, _)| *since)
                .min();
            let Some(since) = first else {
                self.wake.notified().await;
                continue;
            };
            tokio::select! {
                () = tokio::time::sleep_until((since + GATHER).into()) => return,
                () = self.wake.notified() => {}
            }
        }
    }

    /// `member` went on: a model call of its own worked, or its
    /// coordinator retried it. Its next hold is news, and a line of it not
    /// sent yet is moot.
    pub(crate) fn cleared(&self, member: AgentId) {
        let mut inner = lock(&self.inner);
        if !inner.told.remove(&member) {
            return;
        }
        for (_, lines) in inner.waiting.values_mut() {
            lines.retain(|line| line.member != member);
        }
        inner.waiting.retain(|_, (_, lines)| !lines.is_empty());
    }

    /// The lines that waited [`GATHER`] by `now`, taken, per hearer.
    pub(crate) fn take_due(&self, now: Instant) -> Vec<(Hearer, Vec<Line>)> {
        let mut inner = lock(&self.inner);
        let due: Vec<Hearer> = (inner.waiting.iter())
            .filter(|(_, (since, _))| now.saturating_duration_since(*since) >= GATHER)
            .map(|(hearer, _)| hearer.clone())
            .collect();
        (due.into_iter())
            .filter_map(|hearer| {
                let (_, lines) = inner.waiting.remove(&hearer)?;
                Some((hearer, lines))
            })
            .collect()
    }
}

/// A held member as [`diagnose`] reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Held<'a> {
    /// What holds it
    pub(crate) trouble: &'a Trouble,
    /// It runs on a cloud machine of its own
    pub(crate) cloud: bool,
    /// The plan its hold names, and whether another account of that plan
    /// has room here
    pub(crate) plan: Option<(ProviderKind, bool)>,
    /// Its coordinator retried it within the last
    /// [`super::members::RETRY_EVERY`]
    pub(crate) retried: bool,
    /// When a sign-in fix ended lately, the accounts it found refused
    pub(crate) refused: Option<&'a [String]>,
}

/// Whether the coordinator of a member held as `held` can fix the hold,
/// and the line saying what holds it and what fixes it; `None` for
/// trouble a capped retry ends.
pub(crate) fn diagnose(held: &Held<'_>) -> Option<(bool, String)> {
    match held.trouble {
        Trouble::SignIn(why) => Some(sign_in_line(why, held)),
        Trouble::PlanLimit(why) => Some(plan_line(&quoted(why), held)),
        Trouble::Transient(_) => None,
    }
}

/// [`diagnose`] for a sign-in refused for `why`.
fn sign_in_line(why: &str, held: &Held<'_>) -> (bool, String) {
    let (why, accounts) = account::held_accounts(why);
    let reason = account::sign_in_reason(&why);
    let login = account::login_command(&accounts);
    match held.refused {
        _ if !held.cloud => (
            false,
            format!(
                "sign-in refused: {reason}. Their work waits and carries on once the user signs \
                 in again (`{login}`)."
            ),
        ),
        None => (
            true,
            format!(
                "sign-in refused on their machine: {reason}. It may hold a token from before a \
                 refresh: `refresh_sign_in` sets every machine's again and lets them go on, one \
                 first."
            ),
        ),
        Some([]) => (
            false,
            format!(
                "sign-in refused: {reason}, though a sign-in fix just found every account signed \
                 in. Their work waits; they go on once one member's call works, else once the \
                 user signs in again (`{login}`)."
            ),
        ),
        Some(refused) => (
            false,
            format!(
                "sign-in refused: {reason}. A sign-in fix just found {} refused: their work waits \
                 and carries on once the user signs in again (`{login}`).",
                refused.join(", ")
            ),
        ),
    }
}

/// [`diagnose`] for a plan or credit limit, quoted as `why`.
fn plan_line(why: &str, held: &Held<'_>) -> (bool, String) {
    match held.plan {
        Some((plan, true)) if held.cloud && held.retried => (
            true,
            format!(
                "held on a plan limit ({why}) again after a retry, while another {} account has \
                 room here: their machine can't reach it. `cloud_replace` them for a machine with \
                 every account.",
                plan.label()
            ),
        ),
        Some((plan, true)) if held.cloud => (
            true,
            format!(
                "held on a plan limit ({why}) while another {} account has room here: their \
                 turn ran without it. Retry them with `manage_members`, and their next turn gets \
                 every account; if the limit stops them again, `cloud_replace` them.",
                plan.label()
            ),
        ),
        Some((plan, _)) => (
            false,
            format!(
                "waiting on a plan limit ({why}). Their work waits and carries on once {}; to go \
                 on sooner, link another {} account, or say they may use zOS credits until then.",
                carries_on(held.trouble),
                plan.label()
            ),
        ),
        None => (
            false,
            format!(
                "waiting on a usage or credit limit ({why}). Their work waits and carries on \
                 once {}.",
                carries_on(held.trouble)
            ),
        ),
    }
}

/// What a member held on `trouble` waits for before it carries on.
fn carries_on(trouble: &Trouble) -> &'static str {
    match trouble {
        Trouble::PlanLimit(why) => crate::event_loop::recover::plan_wait_until(why),
        _ => "a model call works again",
    }
}

/// `why` as a line quotes it: without the accounts it names (a line's
/// heading says those), a node's `… turn failed: ` or a JSON body, at
/// most [`WHY_CHARS`] characters, without its final stop.
fn quoted(why: &str) -> String {
    let (why, _) = account::held_accounts(why);
    let why = why
        .split_once('{')
        .map_or(why.as_str(), |(before, _)| before);
    let why = why
        .split_once("turn failed: ")
        .map_or(why, |(_, rest)| rest);
    let why = why.trim().trim_end_matches(['-', ':', ',', ' ']);
    let why: String = why.trim().chars().take(WHY_CHARS).collect();
    why.trim_end_matches('.').to_string()
}

/// The plan `why` names, of those that link accounts.
pub(crate) fn plan_named(why: &str) -> Option<ProviderKind> {
    let why = why.to_ascii_lowercase();
    ProviderKind::SUBSCRIPTIONS
        .into_iter()
        .filter(|plan| plan.allows_several())
        .find(|plan| why.contains(&format!("{} plan", plan.label().to_ascii_lowercase())))
}

/// `member` was held on `trouble`: read the hold once, and wait its line
/// for whoever can fix it ([`diagnose`]); a plan or credit limit only the
/// user lifts is told at once instead ([`super::plan_holds`]). Nothing
/// for a member that owes no report, was told of already, or is in no
/// channel.
pub(crate) async fn note_hold(state: &LoopState<'_>, member: AgentId, trouble: &Trouble) {
    let hub = &state.hub;
    let troubles = &hub.coordinated.troubles;
    if matches!(trouble, Trouble::Transient(_)) || hub.inbox.owed_by(member) == 0 {
        return;
    }
    let Some((channel_id, coordinator, boss)) =
        crate::event_loop::inbox::member_channel(hub, member)
    else {
        return;
    };
    let Some((fixable, text)) = diagnosis(state, member, trouble) else {
        return;
    };
    if let (Trouble::PlanLimit(why), false) = (trouble, fixable) {
        troubles.mark_told(member);
        let stopped = super::plan_holds::Stopped {
            member,
            why,
            owes: true,
        };
        return super::plan_holds::note(state, stopped).await;
    }
    let hearer = if fixable {
        Hearer::Coordinator(boss)
    } else {
        Hearer::Channel(channel_id, coordinator)
    };
    let line = Line {
        member,
        name: super::plan_holds::member_name(hub, member),
        text,
        accounts: accounts_of(trouble),
    };
    if troubles.tell(hearer, line, Instant::now()) {
        info!(%member, fixable, "A held member's trouble waits to be told");
    }
}

/// [`diagnose`] of `member`, held on `trouble`, as the hub sees it.
fn diagnosis(state: &LoopState<'_>, member: AgentId, trouble: &Trouble) -> Option<(bool, String)> {
    let hub = &state.hub;
    let plan = match trouble {
        Trouble::PlanLimit(why) => plan_named(why).map(|plan| (plan, has_room(state, plan))),
        _ => None,
    };
    let cloud = state.cloud.is_cloud(member) || lock(&hub.cloud_members).contains(&member);
    let retried = (hub.coordinated.members).retried_lately(member, Instant::now());
    let refused = (hub.coordinated.sign_in).refused_lately(Instant::now());
    diagnose(&Held {
        trouble,
        cloud,
        plan,
        retried,
        refused: refused.as_deref(),
    })
}

/// The accounts `trouble` names.
fn accounts_of(trouble: &Trouble) -> Vec<String> {
    match trouble {
        Trouble::SignIn(why) | Trouble::PlanLimit(why) => account::held_accounts(why).1,
        Trouble::Transient(_) => Vec::new(),
    }
}

/// Whether another account of `plan` linked here has room: there are two
/// or more, and the plan book doesn't have them all at a limit.
fn has_room(state: &LoopState<'_>, plan: ProviderKind) -> bool {
    let accounts: Vec<PlanAccount> = (state.auth.links_of(plan).iter())
        .map(PlanAccount::from)
        .collect();
    let now = aura_core_types::time::now_ms() / 1000;
    accounts.len() > 1 && !crate::harness::plan_book().exhausted(&accounts, now)
}

/// Send the lines that waited [`GATHER`]: each coordinator its notice,
/// each channel its post.
pub(crate) async fn flush_due(state: &LoopState<'_>) {
    flush_at(state, Instant::now()).await;
}

/// [`flush_due`] at `now`.
pub(crate) async fn flush_at(state: &LoopState<'_>, now: Instant) {
    for (hearer, lines) in state.hub.coordinated.troubles.take_due(now) {
        match hearer {
            Hearer::Coordinator(to) => {
                if state.hub.notices.send(notice(to, &lines)).is_err() {
                    warn!(%to, "The loop is gone; held members were not reported");
                }
            }
            Hearer::Channel(channel_id, author) => {
                let mentions = lines.iter().map(|line| line.member).collect();
                let text = format!(
                    "Members held until you act:\n{}",
                    grouped(&lines).join("\n")
                );
                post_note(
                    &state.hub,
                    state.commands,
                    &channel_id,
                    (author, mentions),
                    text,
                )
                .await;
            }
        }
    }
}

/// The notice telling coordinator `to` of `lines`.
pub(crate) fn notice(to: AgentId, lines: &[Line]) -> Notice {
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    let shown = if names.len() > NAMED {
        let more = names.len() - NAMED;
        format!(
            "Members held: {} and {more} more",
            names[..NAMED].join(", ")
        )
    } else {
        format!("Members held: {}", names.join(", "))
    };
    let prompt = format!(
        "Members held on trouble you can fix:\n{}",
        grouped(lines).join("\n")
    );
    Notice {
        to,
        shown,
        prompt,
        inbox: None,
        topic: None,
        urgent: false,
    }
}

/// `lines` under one heading per account they are held on, those whose
/// error names none last; within one, as bullets, members whose lines
/// read the same sharing one.
pub(crate) fn grouped(lines: &[Line]) -> Vec<String> {
    let mut accounts: Vec<&[String]> = Vec::new();
    for line in lines {
        if !accounts.contains(&line.accounts.as_slice()) {
            accounts.push(&line.accounts);
        }
    }
    accounts.sort_by_key(|named| named.is_empty());
    let mut out = Vec::new();
    for named in accounts {
        out.push(heading(named));
        let held_on = lines.iter().filter(|line| line.accounts == named);
        out.extend(bullets(held_on));
    }
    out
}

/// The heading of the lines held on `accounts`.
fn heading(accounts: &[String]) -> String {
    if accounts.is_empty() {
        "Account unknown (the error doesn't name one):".to_string()
    } else {
        format!("On {}:", account::account_text(accounts))
    }
}

/// `lines` as bullets, members whose lines read the same sharing one.
fn bullets<'a>(lines: impl Iterator<Item = &'a Line>) -> Vec<String> {
    let mut groups: Vec<(Vec<&str>, &str)> = Vec::new();
    for line in lines {
        match groups.iter_mut().find(|(_, text)| *text == line.text) {
            Some((names, _)) => names.push(&line.name),
            None => groups.push((vec![&line.name], &line.text)),
        }
    }
    (groups.into_iter())
        .map(|(names, text)| format!("- {}: {text}", names.join(", ")))
        .collect()
}

#[cfg(test)]
#[path = "troubles_tests.rs"]
mod tests;
