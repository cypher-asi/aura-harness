//! The fix for members held on a refused plan sign-in across the cloud
//! machines ([`RefreshSignInTool`], and the user's sign-in): each plan
//! account is checked with its provider, the machines' plan secrets set
//! again, and the held members let go one first, then a few at a time
//! ([`crate::event_loop::recover::resync`] runs it). [`SignInDesk`] is
//! its way to the event loop.
//!
//! ## Invariants
//!
//! - One fix runs at a time, and a coordinator's starts at most once per
//!   [`RESYNC_EVERY`] after the last one a coordinator started: each
//!   sets every secret on boxd again. The user's sign-in isn't limited
//!   and doesn't count: a coordinator may fix right after it.
//! - Nothing secret is in what it says: account labels and counts.

use crate::agent_definitions::REFRESH_SIGN_IN_TOOL_NAME;
use crate::event_loop::inbox;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::HubLink;
use async_trait::async_trait;
use aura_auth::AccountCheck;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine_cloud::hub::PlanResync;
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// Least time between two fixes a coordinator starts.
pub(crate) const RESYNC_EVERY: Duration = Duration::from_secs(2 * 60);
/// How long the accounts a fix found refused are named to coordinators.
const NAMED_FOR: Duration = Duration::from_secs(10 * 60);
/// Longest the tool waits for the fix: a refresh, every secret set, and
/// the secrets settling on boxd.
const WAIT: Duration = Duration::from_secs(3 * 60);
/// Most characters of a reason the log keeps.
const REASON_CHARS: usize = 200;
/// Why a call that isn't a coordinator's is refused.
const NOT_COORDINATOR: &str = "only a channel's coordinator fixes its members' sign-in";

/// Who started a fix, and so who hears how it went.
#[derive(Debug)]
pub(crate) enum Asker {
    /// A coordinator's `refresh_sign_in`, answered through `reply`
    Coordinator {
        by: AgentId,
        reason: Option<String>,
        reply: oneshot::Sender<Result<String, String>>,
    },
    /// The user signed in or linked an account: the app's chat hears
    User,
}

impl Asker {
    /// Whether a coordinator asked, so the fix is rate limited.
    pub(crate) const fn limited(&self) -> bool {
        matches!(self, Self::Coordinator { .. })
    }
}

/// What a fix found, back on the event loop once the secrets settled.
#[derive(Debug)]
pub(crate) struct Pushed {
    pub(crate) asker: Asker,
    /// Each plan account and how its provider took it
    pub(crate) accounts: Vec<AccountCheck>,
    /// What setting the machines' secrets again did, or why it failed
    pub(crate) machines: Result<PlanResync, String>,
}

/// What reaches the event loop on the desk.
#[derive(Debug)]
pub(crate) enum SignInMsg {
    /// Start a fix
    Ask(Asker),
    /// A fix's checks and pushes are done
    Pushed(Box<Pushed>),
}

/// Why a fix doesn't start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Busy {
    /// One runs now
    Running,
    /// A coordinator's may start once this has passed
    Wait(Duration),
}

#[derive(Debug, Default)]
struct Runs {
    running: bool,
    /// When a coordinator last started one
    last: Option<Instant>,
    /// The accounts the last fix found refused, and when it ended
    refused: Vec<String>,
    ended: Option<Instant>,
}

/// Where a fix's messages go, for the event loop, and when fixes ran.
pub(crate) struct SignInDesk {
    tx: mpsc::UnboundedSender<SignInMsg>,
    taken: Mutex<Option<mpsc::UnboundedReceiver<SignInMsg>>>,
    runs: Mutex<Runs>,
}

impl Default for SignInDesk {
    fn default() -> Self {
        let (tx, taken) = mpsc::unbounded_channel();
        Self {
            tx,
            taken: Mutex::new(Some(taken)),
            runs: Mutex::default(),
        }
    }
}

impl SignInDesk {
    /// Leave `msg` for the event loop. `false` when no loop will read it.
    pub(crate) fn send(&self, msg: SignInMsg) -> bool {
        self.tx.send(msg).is_ok()
    }

    /// Where a running fix sends what it found.
    pub(crate) fn sender(&self) -> mpsc::UnboundedSender<SignInMsg> {
        self.tx.clone()
    }

    /// The messages, for the event loop; `None` once taken.
    pub(crate) fn take(&self) -> Option<mpsc::UnboundedReceiver<SignInMsg>> {
        lock(&self.taken).take()
    }

    /// Start a fix at `now`, `limited` when a coordinator asked, unless
    /// one runs or ran too lately.
    pub(crate) fn begin(&self, now: Instant, limited: bool) -> Result<(), Busy> {
        let mut runs = lock(&self.runs);
        if runs.running {
            return Err(Busy::Running);
        }
        if limited {
            let since = runs.last.map(|last| now.saturating_duration_since(last));
            if let Some(wait) = since.and_then(|since| RESYNC_EVERY.checked_sub(since)) {
                if !wait.is_zero() {
                    return Err(Busy::Wait(wait));
                }
            }
        }
        runs.running = true;
        if limited {
            runs.last = Some(now);
        }
        Ok(())
    }

    /// The fix ended at `now`, its provider refusing `refused` accounts.
    pub(crate) fn end(&self, now: Instant, refused: Vec<String>) {
        let mut runs = lock(&self.runs);
        runs.running = false;
        runs.refused = refused;
        runs.ended = Some(now);
    }

    /// The accounts a fix ended within [`NAMED_FOR`] before `now` found
    /// refused: only the user's sign-in helps those. `None` when no fix
    /// ended lately.
    pub(crate) fn refused_lately(&self, now: Instant) -> Option<Vec<String>> {
        let runs = lock(&self.runs);
        let ended = runs.ended?;
        (now.saturating_duration_since(ended) < NAMED_FOR).then(|| runs.refused.clone())
    }
}

/// The tool's definition, which a coordinator's turns offer.
#[must_use]
pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        REFRESH_SIGN_IN_TOOL_NAME,
        "Fix members held on a refused plan sign-in (\"waiting for sign-in\") across your cloud \
         machines: checks each linked plan account with its provider (renewing a refused \
         token), sets every machine's plan secrets again and sends every awake machine its routes \
         again, at work or idle, so its next model call uses the new token, then lets one held member try first and the rest follow a few at a time once it \
         works. Says which accounts only the user's `/login` can fix. At most once every 2 \
         minutes; takes up to a minute.",
        json!({
            "type": "object",
            "properties": {
                "reason": {"type": "string", "description": "What you saw, for the log."}
            }
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
struct Args {
    #[serde(default)]
    reason: Option<String>,
}

/// `refresh_sign_in`.
pub struct RefreshSignInTool {
    link: HubLink,
}

impl RefreshSignInTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for RefreshSignInTool {
    fn name(&self) -> &str {
        REFRESH_SIGN_IN_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = REFRESH_SIGN_IN_TOOL_NAME;
        let args: Args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let answer = match (ctx.caller_agent_id, self.link.hub()) {
            (Some(caller), Some(hub)) => run(&hub, caller, args.reason).await,
            _ => Err(NOT_COORDINATOR.to_string()),
        };
        Ok(match answer {
            Ok(body) => ToolResult::success(name, body),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

/// Check the caller and hand the fix to the loop. Returns its report.
async fn run(hub: &Arc<AgentHub>, by: AgentId, reason: Option<String>) -> Result<String, String> {
    if !inbox::coordinates(hub, by).await {
        return Err(NOT_COORDINATOR.to_string());
    }
    let reason = reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(|reason| reason.chars().take(REASON_CHARS).collect());
    let (reply, answer) = oneshot::channel();
    let asker = Asker::Coordinator { by, reason, reply };
    if !hub.coordinated.sign_in.send(SignInMsg::Ask(asker)) {
        return Err("the app is shutting down".to_string());
    }
    match tokio::time::timeout(WAIT, answer).await {
        Ok(Ok(report)) => report,
        Ok(Err(_)) => Err("the app is shutting down".to_string()),
        Err(_) => Err(format!(
            "the fix didn't finish in {}s; held members' chats show when they go on",
            WAIT.as_secs()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Asker, Busy, RefreshSignInTool, SignInDesk, SignInMsg, NAMED_FOR, NOT_COORDINATOR,
        RESYNC_EVERY,
    };
    use crate::event_loop::channels::{add_agent, create_channel};
    use crate::event_loop::subagents::tests::fixture;
    use crate::event_loop::HubLink;
    use aura_core_types::AgentId;
    use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
    use aura_store_db::NewChannel;
    use serde_json::json;
    use std::time::{Duration, Instant};

    async fn call(tool: &RefreshSignInTool, caller: AgentId) -> (bool, String) {
        let sandbox = tempfile::tempdir().unwrap();
        let mut ctx =
            ToolContext::new(Sandbox::new(sandbox.path()).unwrap(), ToolConfig::default());
        ctx.caller_agent_id = Some(caller);
        let result = tool
            .execute(&ctx, json!({"reason": "members wait for sign-in"}))
            .await
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        (result.ok, said)
    }

    #[tokio::test]
    async fn only_a_coordinator_asks_and_the_loop_answers_it() {
        let fixture = fixture("unused");
        let site = NewChannel {
            slug: "site".to_string(),
            title: "site".to_string(),
            ..NewChannel::default()
        };
        let site = create_channel(&fixture.hub, site).await.unwrap();
        let member = add_agent(&fixture.hub, site.coordinator, "reviewer")
            .unwrap()
            .agent_id();
        let link = HubLink::default();
        link.set(&fixture.hub);
        let tool = RefreshSignInTool::new(link);

        let (ok, why) = call(&tool, member).await;
        assert!(!ok && why.contains(NOT_COORDINATOR), "{why}");

        let mut desk = fixture.hub.coordinated.sign_in.take().expect("the desk");
        let loop_side = tokio::spawn(async move {
            let Some(SignInMsg::Ask(Asker::Coordinator { by, reason, reply })) = desk.recv().await
            else {
                panic!("a coordinator's ask");
            };
            assert_eq!(reason.as_deref(), Some("members wait for sign-in"));
            reply.send(Ok("fixed".to_string())).unwrap();
            by
        });
        let (ok, said) = call(&tool, site.coordinator).await;
        assert!(ok && said.contains("fixed"), "{said}");
        assert_eq!(loop_side.await.unwrap(), site.coordinator);
    }

    #[test]
    fn one_fix_runs_at_a_time_and_a_coordinators_waits_its_turn() {
        let desk = SignInDesk::default();
        let now = Instant::now();
        assert_eq!(desk.begin(now, true), Ok(()));
        assert_eq!(desk.begin(now, false), Err(Busy::Running));
        desk.end(now, Vec::new());
        let later = now + Duration::from_secs(30);
        assert_eq!(
            desk.begin(later, true),
            Err(Busy::Wait(RESYNC_EVERY - Duration::from_secs(30)))
        );
        assert_eq!(
            desk.begin(later, false),
            Ok(()),
            "the user's sign-in isn't limited"
        );
        desk.end(later, Vec::new());
        assert_eq!(desk.begin(now + RESYNC_EVERY, true), Ok(()));
    }

    #[test]
    fn the_users_sign_in_does_not_make_a_coordinator_wait() {
        let desk = SignInDesk::default();
        let now = Instant::now();
        assert_eq!(desk.begin(now, false), Ok(()), "the user signed in");
        desk.end(now, Vec::new());
        assert_eq!(
            desk.begin(now + Duration::from_secs(5), true),
            Ok(()),
            "members still held right after it: the coordinator may fix"
        );
    }

    #[test]
    fn the_accounts_a_fix_found_refused_are_named_for_a_while() {
        let desk = SignInDesk::default();
        let now = Instant::now();
        assert_eq!(desk.refused_lately(now), None);
        desk.begin(now, false).unwrap();
        desk.end(now, vec!["Claude (work)".to_string()]);
        assert_eq!(
            desk.refused_lately(now + Duration::from_secs(60)),
            Some(vec!["Claude (work)".to_string()])
        );
        assert_eq!(desk.refused_lately(now + NAMED_FOR), None);
    }
}
