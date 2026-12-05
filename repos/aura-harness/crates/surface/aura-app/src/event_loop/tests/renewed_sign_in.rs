//! A member paused on a refused sign-in carries on by itself once the
//! plan's tokens are renewed (any process's refresh changes the vault),
//! with no sign-in and no other call working; until then it waits.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::recover::{self, tick_at, Trouble};
use aura_core_auth::{LinkStatus, LinkedAccount, OAuthTokens, Owner, ProviderKind};
use chrono::{Duration as Span, Utc};
use std::path::Path;

const MINUTE_MS: u64 = 60_000;

/// A Claude link of `owner` in the vault at `dir`, its token expiring
/// in `minutes`.
fn link_claude(dir: &Path, owner: &Owner, minutes: i64) {
    let expires_at = Utc::now() + Span::minutes(minutes);
    let link = LinkedAccount {
        id: "renewed-sign-in".into(),
        provider: ProviderKind::Claude,
        owner: owner.clone(),
        subject: "subject".into(),
        label: "me@x.com".into(),
        client_id: "client".into(),
        plan_enabled: true,
        expires_at,
        created_at: Utc::now(),
        status: LinkStatus::Active,
        plan: None,
        token_tail: None,
    };
    let tokens = OAuthTokens {
        access_token: format!("token-{minutes}"),
        refresh_token: None,
        id_token: None,
        scope: String::new(),
        expires_at,
        issued_at: None,
    };
    Vault::files_at(dir).put_link(&link, &tokens).unwrap();
}

#[tokio::test]
async fn a_paused_member_carries_on_once_the_plan_tokens_are_renewed() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let dir = b._auth_dir.path().to_path_buf();
    let owner = b.auth.owner();
    link_claude(&dir, &owner, 60);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), "fix it").await;
    let _assignment = notices.try_recv().unwrap();

    let revoked = Trouble::SignIn("OAuth access token has been revoked.".into());
    assert!(recover::hold_turn(&state, member, &revoked).await);
    tick_at(&mut state, aura_core_types::time::now_ms() + MINUTE_MS).await;
    assert!(
        state.hub.recovery.sign_in_wait(member).is_some(),
        "the same tokens: it waits"
    );
    assert!(!state.hub.is_running(member));

    // Another process refreshed the plan's token.
    link_claude(&dir, &owner, 480);
    tick_at(&mut state, aura_core_types::time::now_ms() + MINUTE_MS).await;
    assert!(state.hub.recovery.sign_in_wait(member).is_none());
    assert!(state.hub.is_running(member), "carried on by itself");
    while state.hub.is_running(member) {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    let asked = user_texts(&state, member);
    assert!(
        asked
            .last()
            .is_some_and(|text| text.contains("Your model sign-in works again")),
        "{asked:?}"
    );
}
