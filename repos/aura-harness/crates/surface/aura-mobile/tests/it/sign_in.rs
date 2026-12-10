//! Signing in with zID on the phone, reaching the desktop signed in with
//! the same zID identity, and signing out.

use crate::api::Received;
use crate::phone::{eventually, texts, until, Kept, World, DESKTOP, EMAIL, PASSWORD};
use aura_mobile::{Field, Screen, Session, SessionStore};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_with_zid_reaches_the_desktop_of_the_same_identity() {
    let world = World::start().await;
    let store = Kept::default();
    let mut app = world.phone(&store);
    app.set_field(Field::Email, EMAIL);
    app.set_field(Field::Password, PASSWORD);
    assert!(app.activate("sign-in"));

    // Only Ada's desktop is listed, so the app opens straight on it.
    until(&mut app, "Ada's desktop", |app| {
        *app.screen() == Screen::Channels(DESKTOP)
    })
    .await;
    let kept = store.load().expect("the sign-in is kept");
    assert_eq!(kept.identity(), world.identity);
    assert_eq!(kept.name(), EMAIL);
    assert!(texts(&mut app)
        .iter()
        .any(|t| t == "AURA of ada@example.com"));

    assert!(app.activate("channel:c1"));
    app.set_field(Field::Composer, "hello from the phone");
    assert!(app.activate("send"));
    eventually("the command", || !world.api.received().is_empty()).await;
    assert_eq!(
        world.api.received(),
        vec![Received {
            identity: world.identity.clone(),
            device: DESKTOP,
            body: json!({ "type": "send", "channel": "c1", "text": "hello from the phone" }),
        }]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_is_refused_on_the_sign_in_screen() {
    let world = World::start().await;
    let store = Kept::default();
    let mut app = world.phone(&store);
    app.set_field(Field::Email, EMAIL);
    app.set_field(Field::Password, "wrong-password");
    assert!(app.activate("sign-in"));
    until(&mut app, "the refusal", |app| {
        texts(app)
            .iter()
            .any(|t| t.contains("That email and password were not accepted."))
    })
    .await;
    assert_eq!(*app.screen(), Screen::SignIn);
    assert!(store.load().is_none());
    assert!(world.api.received().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_revokes_the_session_at_zauth_and_forgets_it() {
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

    assert!(app.activate("sign-out"));
    until(&mut app, "the sign-in screen", |app| {
        *app.screen() == Screen::SignIn
    })
    .await;
    assert!(store.load().is_none());
    eventually("the revocation", || world.zauth.session(&id).revoked).await;
}
