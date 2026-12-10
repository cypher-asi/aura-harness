//! The session's [`crate::notes::sign_in`]: the zID session's token,
//! asked for on the sync worker's plain thread.

use crate::notes::sign_in;
use aura_auth::{AuthManager, Vault, ZidIdentity, ZidSession};
use std::sync::Arc;
use tempfile::TempDir;

fn manager(dir: &TempDir) -> Arc<AuthManager> {
    let vault = Vault::files_at(dir.path());
    let zid = Arc::new(ZidIdentity::new().unwrap());
    Arc::new(AuthManager::with_identity(vault, zid))
}

/// A session whose token holds for an hour, so asking needs no renewal.
fn fresh_session() -> ZidSession {
    let now = chrono::Utc::now();
    ZidSession {
        access_token: "zid-access".into(),
        refresh_token: "zid-refresh".into(),
        session_id: "s-1".into(),
        machine_id: "m-1".into(),
        identity_id: "4f1c0000-0000-0000-0000-000000000001".into(),
        email: "ada@example.com".into(),
        expires_at: now + chrono::Duration::hours(1),
        created_at: now,
    }
}

/// What the hook hands out when asked from a plain thread, as the sync
/// worker asks.
fn asked_from_a_plain_thread(hook: Arc<dyn crate::notes::NotesSignIn>) -> Option<String> {
    std::thread::spawn(move || hook.access_token())
        .join()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signed_in_session_hands_notes_its_zid_token() {
    let dir = TempDir::new().unwrap();
    let auth = manager(&dir);
    auth.vault().save_zid_session(&fresh_session()).unwrap();
    let hook = sign_in(&auth);
    let token = tokio::task::spawn_blocking(move || asked_from_a_plain_thread(hook))
        .await
        .unwrap();
    assert_eq!(token.as_deref(), Some("zid-access"));
}

#[tokio::test(flavor = "multi_thread")]
async fn signed_out_notes_gets_no_token() {
    let dir = TempDir::new().unwrap();
    let hook = sign_in(&manager(&dir));
    let token = tokio::task::spawn_blocking(move || asked_from_a_plain_thread(hook))
        .await
        .unwrap();
    assert_eq!(token, None);
}

#[test]
fn a_hook_made_outside_a_runtime_hands_out_nothing() {
    let dir = TempDir::new().unwrap();
    let auth = manager(&dir);
    auth.vault().save_zid_session(&fresh_session()).unwrap();
    assert_eq!(asked_from_a_plain_thread(sign_in(&auth)), None);
}
