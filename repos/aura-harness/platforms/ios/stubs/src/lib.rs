//! `aura-ios-stubs`: what the iPhone app's UI tests
//! (`platforms/ios/AuraUITests`) sign in against on a simulator.
//!
//! It runs aura-mobile's own test stubs (`crates/surface/aura-mobile/
//! tests/it/`, shared by path so there is one of each): zauth with real
//! OPAQUE over zauth's suite, rotating refresh tokens and revocation, and
//! aura-api's device relay, keyed by zID identity. They listen on
//! `127.0.0.1` in the XCUITest runner's process, which shares the Mac's
//! loopback with the app under test. One user is registered, and their
//! desktop shares one channel.
//!
//! The UI-test target links this library; the app never does.

// A test fixture: a stub that can't start is a failed test, so it may
// unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[allow(dead_code)]
#[path = "../../../../crates/surface/aura-mobile/tests/it/zauth.rs"]
mod zauth;

#[allow(dead_code)]
#[path = "../../../../crates/surface/aura-mobile/tests/it/api.rs"]
mod api;

use aura_auth_zid::ZidClient;
use aura_ui_relay::Client;
use serde_json::json;
use std::ffi::{c_char, CString};
use std::sync::{mpsc, OnceLock};
use uuid::Uuid;

/// The user the UI tests sign in as.
pub const EMAIL: &str = "ada@example.com";
pub const PASSWORD: &str = "Correct-Horse-9";
/// The name of the user's desktop, and of its one channel.
pub const DESKTOP_NAME: &str = "AURA of ada@example.com";
pub const CHANNEL_TITLE: &str = "Release";
const DESKTOP: Uuid = Uuid::from_u128(42);

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it.
use workspace_hack as _;

/// The running stubs: their origins.
pub struct Stubs {
    pub api: String,
    pub zauth: String,
}

impl Stubs {
    /// Start zauth and aura-api, register [`EMAIL`] and publish their
    /// desktop under their own zID sign-in, as the desktop app does.
    /// Runs inside a Tokio runtime, which the stubs' servers stay on.
    pub async fn start() -> Self {
        let zauth = zauth::Zauth::start().await;
        let api = api::Api::start(&zauth).await;
        zauth.register(EMAIL, PASSWORD);
        let session = ZidClient::with_origin(&zauth.origin)
            .unwrap()
            .login(EMAIL, PASSWORD)
            .await
            .unwrap();
        Client::new(&api.origin)
            .unwrap()
            .publish(&session.access_token, DESKTOP, &api::desktop(DESKTOP_NAME))
            .await
            .unwrap();
        Self {
            api: api.origin,
            zauth: zauth.origin,
        }
    }

    /// What the UI tests read: the origins, the user and what the app
    /// shows once signed in.
    #[must_use]
    pub fn describe(&self) -> String {
        json!({
            "api": self.api,
            "zauth": self.zauth,
            "email": EMAIL,
            "password": PASSWORD,
            "desktop": DESKTOP_NAME,
            "channel": CHANNEL_TITLE,
        })
        .to_string()
    }
}

/// The stubs of this process, started on first use on a thread of their
/// own that keeps serving until the process ends.
fn started() -> &'static CString {
    static STARTED: OnceLock<CString> = OnceLock::new();
    STARTED.get_or_init(|| {
        let (described, description) = mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let stubs = Stubs::start().await;
                described.send(stubs.describe()).unwrap();
                std::future::pending::<()>().await;
            });
        });
        CString::new(description.recv().unwrap()).unwrap()
    })
}

/// Start this process's stubs (once) and describe them as JSON:
/// `{api, zauth, email, password, desktop, channel}`. The string lives
/// as long as the process; never free it.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn aura_stubs_start() -> *const c_char {
    started().as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn the_stubs_sign_in_the_user_and_list_their_desktop() {
        // SAFETY: a NUL-terminated string that lives as long as the process.
        #[allow(unsafe_code)]
        let described = unsafe { CStr::from_ptr(aura_stubs_start()) };
        let stubs: serde_json::Value =
            serde_json::from_str(described.to_str().unwrap()).unwrap();
        assert_eq!(stubs["email"], EMAIL);
        assert_eq!(started().as_ptr(), aura_stubs_start(), "started once");

        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let zauth = ZidClient::with_origin(stubs["zauth"].as_str().unwrap()).unwrap();
            assert!(zauth.login(EMAIL, "wrong-password").await.is_err());
            let session = zauth.login(EMAIL, PASSWORD).await.unwrap();
            let relay = Client::new(stubs["api"].as_str().unwrap()).unwrap();
            let devices = relay.devices(&session.access_token).await.unwrap();
            let names: Vec<&str> = devices.iter().map(|d| d.state.name.as_str()).collect();
            assert_eq!(names, vec![DESKTOP_NAME]);
            assert_eq!(devices[0].state.channels[0].title, CHANNEL_TITLE);
        });
    }
}
