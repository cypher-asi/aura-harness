//! A member a spent plan holds shows as held wherever its coordinator
//! looks, and its channel hears of it once: not again when a sign-in
//! lets the hold go, only once a call of its own worked. Another agent's
//! call working doesn't let it go before the reset its limit named.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::cloud::hub::PlacedAgent;
use crate::cloud::CloudHub;
use crate::event_loop::coordinator_view::troubles::{self, GATHER};
use crate::event_loop::recover::{self, Trouble};
use aura_core_auth::{LinkStatus, LinkedAccount, OAuthTokens, Owner, ProviderKind};
use aura_engine_cloud::hub::test_support as hooks;
use chrono::Utc;
use std::path::Path;
use std::time::Instant;

const LIMIT: &str =
    "node n1 turn failed: Claude plan limit reached (weekly window); it resets in 3d 4h.";

/// End `member`'s cloud turn on the spent plan.
async fn spend_plan(state: &mut LoopState<'_>, member: AgentId) {
    subagents::lock(&state.hub.cloud_turns).insert(member);
    let outcome = cloud::TurnOutcome {
        failure: Some(LIMIT.to_string()),
        messages: None,
        said: None,
    };
    cloud::handle_ended(state, cloud::Ended::Turn(member, Some(outcome))).await;
}

/// The posts in `member`'s channel.
fn posts(state: &LoopState<'_>, member: AgentId) -> Vec<String> {
    let (channel_id, _, _) = crate::event_loop::inbox::member_channel(&state.hub, member).unwrap();
    let store = state.hub.channels.as_ref().unwrap();
    let posts = store.posts(&channel_id, None).unwrap();
    posts.into_iter().map(|post| post.text).collect()
}

/// Flush what waited a whole gather window.
async fn flush(state: &LoopState<'_>) {
    troubles::flush_at(state, Instant::now() + GATHER).await;
}

/// `member`, just held on [`LIMIT`], was told of at once: one post the
/// user reads, and a notice for `coordinator`.
fn told_at_once(
    state: &LoopState<'_>,
    (coordinator, member): (AgentId, AgentId),
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<crate::event_loop::notices::Notice>,
) {
    let posted = posts(state, member);
    assert_eq!(posted.len(), 1, "{posted:?}");
    let heading = "Plan limit reached on an account the error doesn't name (weekly window):\n";
    assert!(
        posted[0].starts_with(&format!("{heading}- Held: ")),
        "{}",
        posted[0]
    );
    let told = notices.try_recv().expect("the coordinator hears at once");
    assert_eq!(told.to, coordinator);
    assert!(
        told.prompt.contains("The user was just told"),
        "{}",
        told.prompt
    );
}

/// A cloud hub that places `member` on a machine of its own, as moving it
/// to the cloud does, outside any cloud channel.
pub(super) fn hub_placing(member: AgentId, dir: &Path) -> Arc<CloudHub> {
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(RocksStore::open(dir.join("db"), false).unwrap());
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.join("cloud"),
        Arc::new(aura_engine_cloud::FakeProvider::new()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let placed = PlacedAgent {
        zns: "0://member".into(),
        name: "eng".into(),
        code: None,
        project: "p1".into(),
        project_dir: dir.join("project"),
        machine: "aura-eng9-1efc".into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    };
    hooks::insert_placement(&hub, member.to_hex(), placed);
    hub
}

/// Link two Claude accounts of `owner` in the vault at `dir`.
fn link_two_claude_accounts(dir: &Path, owner: &Owner) {
    let vault = Vault::files_at(dir);
    for subject in ["spent", "room"] {
        let link = LinkedAccount {
            id: format!("held-members-{subject}"),
            provider: ProviderKind::Claude,
            owner: owner.clone(),
            subject: subject.into(),
            label: format!("{subject}@x.com"),
            client_id: "client".into(),
            plan_enabled: true,
            expires_at: Utc::now(),
            created_at: Utc::now(),
            status: LinkStatus::Active,
            plan: None,
            token_tail: None,
        };
        let tokens = OAuthTokens {
            access_token: "t".into(),
            refresh_token: None,
            id_token: None,
            scope: String::new(),
            expires_at: Utc::now(),
            issued_at: None,
        };
        vault.put_link(&link, &tokens).unwrap();
    }
}

#[tokio::test]
async fn a_member_on_a_machine_of_its_own_held_while_an_account_has_room_is_its_coordinators() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    link_two_claude_accounts(b._auth_dir.path(), &b.auth.owner());
    let cloud_dir = TempDir::new().unwrap();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(hub_placing(member, cloud_dir.path()));
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();

    let spent = Trouble::PlanLimit(LIMIT.to_string());
    assert!(recover::hold_turn(&state, member, &spent).await);
    flush(&state).await;

    let notice = notices.try_recv().expect("its coordinator hears of it");
    assert_eq!(notice.to, coordinator);
    let prompt = &notice.prompt;
    assert!(
        prompt.contains("Retry them with `manage_members`"),
        "{prompt}"
    );
    assert!(
        posts(&state, member).is_empty(),
        "nothing waits on the user"
    );
}

#[tokio::test]
async fn a_member_held_on_a_spent_plan_shows_held_and_its_channel_hears_once() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();
    let before = channels::members_now(&state.hub, coordinator).unwrap();
    assert!(before.contains(": free"), "{before}");

    spend_plan(&mut state, member).await;
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert_eq!(state.hub.inbox.owed_by(member), 1, "its work waits");
    told_at_once(&state, (coordinator, member), &mut notices);
    let view = crate::event_loop::standing::state_of(&state.hub, member);
    assert_eq!(view.state, "waiting on a plan limit");
    let now = channels::members_now(&state.hub, coordinator).unwrap();
    let held = ": held: plan limit (account unknown)";
    assert_eq!(now.replace(held, ": free"), before, "only its state grows");
    let said =
        assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "and this").await;
    assert!(said.contains("held on a plan limit"), "{said}");
    let _second = notices.try_recv().unwrap();

    // Nothing gathers for a later post.
    flush(&state).await;
    assert_eq!(posts(&state, member).len(), 1);
    assert!(notices.try_recv().is_err(), "one notice");

    // Held again as the plan is still spent: nothing new.
    let spent = Trouble::PlanLimit(LIMIT.to_string());
    assert!(recover::hold_turn(&state, member, &spent).await);
    flush(&state).await;
    assert_eq!(posts(&state, member).len(), 1);
    assert!(notices.try_recv().is_err(), "still one notice");

    // The coordinator's call works, which says nothing of the member's
    // account: it waits for the reset its limit named.
    recover::model_worked(&mut state, coordinator).await;
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert!(!state.hub.is_running(member));
    // An account is linked: the hold goes, but the member wasn't heard
    // from, so it is still told of.
    recover::signed_in(&mut state).await;
    assert!(state.hub.recovery.plan_wait(member).is_none());
    assert!(state.hub.coordinated.troubles.told(member));
    // Its own call works as it carries on: its next hold is news.
    while state.hub.is_running(member) {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    assert!(!state.hub.coordinated.troubles.told(member));
}

/// End `member`'s cloud turn on a sign-in its machine says `why` of.
async fn refuse_sign_in(state: &mut LoopState<'_>, member: AgentId, why: &str) {
    subagents::lock(&state.hub.cloud_turns).insert(member);
    let outcome = cloud::TurnOutcome {
        failure: Some(why.to_string()),
        messages: None,
        said: None,
    };
    cloud::handle_ended(state, cloud::Ended::Turn(member, Some(outcome))).await;
}

#[tokio::test]
async fn a_member_held_on_a_sign_in_names_its_account_wherever_it_shows() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();

    let why =
        "node n1 turn failed: API error (status 401): 401 Unauthorized - {\"type\":\"error\"} \
               (account: Claude Max, ann@example.com)";
    refuse_sign_in(&mut state, member, why).await;
    assert!(state.hub.recovery.sign_in_wait(member).is_some());

    let row = state.hub.member_rows().remove(&member).unwrap();
    assert!(row.waiting_for_sign_in);
    assert_eq!(
        row.held_account.as_deref(),
        Some("Claude Max, ann@example.com")
    );
    let view = crate::event_loop::standing::state_of(&state.hub, member);
    let said = view.why.unwrap();
    assert!(
        said.starts_with("Claude Max, ann@example.com: the provider refused the sign-in (401)"),
        "{said}"
    );
    let now = channels::members_now(&state.hub, coordinator).unwrap();
    assert!(
        now.contains(": held: sign-in (Claude Max, ann@example.com)"),
        "{now}"
    );

    flush(&state).await;
    let posted = posts(&state, member);
    assert_eq!(posted.len(), 1, "{posted:?}");
    assert!(
        posted[0].contains("On Claude Max, ann@example.com:\n- "),
        "{}",
        posted[0]
    );
    assert!(!posted[0].contains('{'), "no JSON: {}", posted[0]);
}
