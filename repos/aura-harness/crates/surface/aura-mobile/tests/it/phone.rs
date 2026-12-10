//! The phone app between the stub zauth and the stub aura-api: what the
//! tests share.

use crate::api::{self, Api};
use crate::zauth::Zauth;
use aura_auth_zid::ZidClient;
use aura_core_auth::ZidSession;
use aura_mobile::{App, MemoryStore, Options, Session, SessionStore};
use aura_ui_relay::Client;
use aura_ui_wgpu::Fonts;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;
use zui::{Edges, Size};

pub const EMAIL: &str = "ada@example.com";
pub const PASSWORD: &str = "Correct-Horse-9";
pub const DESKTOP: Uuid = Uuid::from_u128(42);
/// Another user's desktop, which Ada's phone must not see
pub const OTHER_DESKTOP: Uuid = Uuid::from_u128(43);

/// A store the test can read after the app keeps a sign-in in it.
#[derive(Default, Clone)]
pub struct Kept(Arc<MemoryStore>);

impl SessionStore for Kept {
    fn load(&self) -> Option<Session> {
        self.0.load()
    }

    fn save(&self, session: &Session) {
        self.0.save(session);
    }

    fn clear(&self) {
        self.0.clear();
    }
}

/// zauth with Ada (and Bob) registered, aura-api, and each user's
/// desktop published under their own zID sign-in.
pub struct World {
    pub zauth: Zauth,
    pub api: Api,
    pub identity: String,
}

impl World {
    pub async fn start() -> Self {
        let zauth = Zauth::start().await;
        let api = Api::start(&zauth).await;
        let identity = zauth.register(EMAIL, PASSWORD);
        zauth.register("bob@example.com", "Bobs-Password-1");
        let world = Self {
            zauth,
            api,
            identity,
        };
        world.publish(EMAIL, PASSWORD, DESKTOP).await;
        world
            .publish("bob@example.com", "Bobs-Password-1", OTHER_DESKTOP)
            .await;
        world
    }

    /// A zID sign-in of `email`, as the desktop (or an earlier run of the
    /// phone) made it.
    pub async fn login(&self, email: &str, password: &str) -> ZidSession {
        let client = ZidClient::with_origin(&self.zauth.origin).unwrap();
        client.login(email, password).await.unwrap()
    }

    /// The desktop of `email` shares its channels, signed in with zID.
    async fn publish(&self, email: &str, password: &str, device: Uuid) {
        let session = self.login(email, password).await;
        let relay = Client::new(&self.api.origin).unwrap();
        let state = api::desktop(&format!("AURA of {email}"));
        relay
            .publish(&session.access_token, device, &state)
            .await
            .unwrap();
    }

    /// The phone app against this world, keeping its sign-in in `store`.
    pub fn phone(&self, store: &Kept) -> App {
        let options = Options {
            api: self.api.origin.clone(),
            zauth: self.zauth.origin.clone(),
            demo: false,
            native_fields: false,
        };
        App::new(&options, Box::new(store.clone()))
    }
}

/// The texts of `app`'s next frame.
pub fn texts(app: &mut App) -> Vec<String> {
    let fonts = Fonts::new();
    let frame = app.render(Size::new(393.0, 852.0), Edges::default(), &fonts);
    frame.list.texts().into_iter().map(str::to_string).collect()
}

/// Poll `app` until `done` holds, for at most ten seconds.
pub async fn until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll();
        if done(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what} on {:?}",
            app.screen()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Wait, for at most ten seconds, until `done` holds.
pub async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
