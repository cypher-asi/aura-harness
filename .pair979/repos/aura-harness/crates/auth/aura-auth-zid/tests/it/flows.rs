//! Signing in, renewing and signing out, end to end over HTTP.

use crate::stub::Zauth;
use aura_auth_zid::{ZidClient, ZidIdentity};
use aura_core_auth::{AuthError, IdentityProvider, Owner, ProviderKind};
use chrono::Utc;

const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "Correct-Horse-9";

async fn signed_up() -> (Zauth, ZidClient, String) {
    let zauth = Zauth::start().await;
    let identity = zauth.register(EMAIL, PASSWORD);
    let client = ZidClient::with_origin(&zauth.origin).unwrap();
    (zauth, client, identity)
}

#[tokio::test]
async fn signing_in_names_the_identity_from_the_token() {
    let (zauth, client, identity) = signed_up().await;
    let session = client.login(EMAIL, PASSWORD).await.unwrap();
    assert_eq!(session.identity_id, identity);
    assert_eq!(session.email, EMAIL);
    assert_eq!(session.machine_id, "machine-login");
    assert_eq!(
        session.owner(),
        Owner::Zid {
            user_id: identity.clone()
        }
    );
    let kept = zauth.session(&session.session_id);
    assert_eq!(kept.access_token, session.access_token);
    assert_eq!(kept.refresh_token, session.refresh_token);
}

#[tokio::test]
async fn a_wrong_password_or_unknown_email_is_refused() {
    let (_zauth, client, _) = signed_up().await;
    for (email, password) in [(EMAIL, "wrong-password"), ("bob@example.com", PASSWORD)] {
        let error = client.login(email, password).await.unwrap_err();
        assert!(
            matches!(error, AuthError::Rejected { status: 401, ref code, .. } if code == "PASSWORD_NOT_VERIFIED"),
            "{email}: {error}"
        );
        assert!(error.to_string().contains("can't tell which"), "{error}");
    }
}

#[tokio::test]
async fn a_refresh_rotates_the_tokens_and_a_spent_one_ends_the_session() {
    let (zauth, client, identity) = signed_up().await;
    let first = client.login(EMAIL, PASSWORD).await.unwrap();
    let second = client.refresh(&first).await.unwrap();
    assert_ne!(second.access_token, first.access_token);
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(second.session_id, first.session_id);
    assert_eq!(second.identity_id, identity);

    let reused = client.refresh(&first).await.unwrap_err();
    assert!(matches!(reused, AuthError::ReauthRequired(_)), "{reused}");
    assert!(zauth.session(&first.session_id).revoked);
    let after = client.refresh(&second).await.unwrap_err();
    assert!(matches!(after, AuthError::ReauthRequired(_)), "{after}");
}

#[tokio::test]
async fn revoking_ends_the_session_with_its_bearer() {
    let (zauth, client, _) = signed_up().await;
    let session = client.login(EMAIL, PASSWORD).await.unwrap();
    client.revoke(&session).await.unwrap();
    assert!(zauth.session(&session.session_id).revoked);
    assert!(matches!(
        client.refresh(&session).await,
        Err(AuthError::ReauthRequired(_))
    ));
}

#[tokio::test]
async fn signing_out_an_expiring_session_renews_it_first() {
    let (zauth, client, _) = signed_up().await;
    let mut session = client.login(EMAIL, PASSWORD).await.unwrap();
    session.expires_at = Utc::now();
    let identity = ZidIdentity::with_client(client);
    assert_eq!(identity.kind(), ProviderKind::Zid);
    identity.logout(&session).await;
    assert_eq!(zauth.refreshes(), 1);
    assert!(zauth.session(&session.session_id).revoked);
}

#[tokio::test]
async fn an_unreachable_zauth_is_unavailable() {
    let client = ZidClient::with_origin("http://127.0.0.1:9").unwrap();
    let error = client.login(EMAIL, PASSWORD).await.unwrap_err();
    assert!(matches!(error, AuthError::Unavailable(_)), "{error}");
}
