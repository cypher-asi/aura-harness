//! Keeping the zID sign-in alive: zauth's access tokens last 15 minutes
//! and its refresh tokens rotate, so each renewal is kept.

use crate::phone::{eventually, texts, until, Kept, World, DESKTOP, EMAIL, PASSWORD};
use aura_mobile::{Field, Screen, Session, SessionStore};
use chrono::{Duration, Utc};

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_session_with_an_expired_token_is_renewed_and_kept() {
    let world = World::start().await;
    let mut session = world.login(EMAIL, PASSWORD).await;
    let id = session.session_id.clone();
    let spent = session.refresh_token.clone();
    session.expires_at = Utc::now() - Duration::minutes(1);
    let store = Kept::default();
    store.save(&Session::from(session));

    let mut app = world.phone(&store);
    until(&mut app, "Ada's desktop", |app| {
        *app.screen() == Screen::Channels(DESKTOP)
    })
    .await;
    assert_eq!(world.zauth.refreshes(), 1);
    let kept = store.load().unwrap();
    let live = world.zauth.session(&id);
    assert_ne!(kept.zid().refresh_token, spent, "the rotated token is kept");
    assert_eq!(kept.zid().refresh_token, live.refresh_token);
    assert_eq!(kept.token(), live.access_token);
    assert!(kept.zid().expires_at > Utc::now());
    assert_eq!(world.api.refused(), 0, "no expired token reached aura-api");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_aura_api_refuses_is_renewed_once_and_tried_again() {
    let world = World::start().await;
    let session = world.login(EMAIL, PASSWORD).await;
    let id = session.session_id.clone();
    let store = Kept::default();
    store.save(&Session::from(session));
    let mut app = world.phone(&store);
    until(&mut app, "Ada's desktop", |app| {
        *app.screen() == Screen::Channels(DESKTOP)
    })
    .await;
    assert_eq!(
        world.zauth.refreshes(),
        0,
        "an unexpired token is used as is"
    );

    // aura-api stops taking the token before the phone thinks it expired.
    world.zauth.expire_access(&id);
    assert!(app.activate("channel:c1"));
    app.set_field(Field::Composer, "still here");
    assert!(app.activate("send"));
    eventually("the command", || !world.api.received().is_empty()).await;
    assert!(world.api.refused() >= 1);
    assert!(world.zauth.refreshes() >= 1);
    until(&mut app, "the renewal kept", |_| {
        store.load().map(|s| s.zid().refresh_token.clone())
            == Some(world.zauth.session(&id).refresh_token)
    })
    .await;
    assert!(matches!(app.screen(), Screen::Channel(DESKTOP, _)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_zauth_ended_signs_out_and_is_forgotten() {
    let world = World::start().await;
    let mut session = world.login(EMAIL, PASSWORD).await;
    world.zauth.revoke(&session.session_id);
    session.expires_at = Utc::now() - Duration::minutes(1);
    let store = Kept::default();
    store.save(&Session::from(session));

    let mut app = world.phone(&store);
    until(&mut app, "the sign-in screen saying why", |app| {
        texts(app)
            .iter()
            .any(|t| t.contains("Your sign-in ended. Sign in again."))
    })
    .await;
    assert_eq!(*app.screen(), Screen::SignIn);
    assert!(store.load().is_none());
    assert!(world.api.received().is_empty());
}
