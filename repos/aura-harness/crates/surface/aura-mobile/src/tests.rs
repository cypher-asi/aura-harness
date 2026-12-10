use crate::keys::{self, Field, Target};
use crate::store::{decode, encode, MemoryStore, SessionStore};
use crate::zid::Session;
use aura_core_auth::ZidSession;
use chrono::{TimeZone, Utc};
use uuid::Uuid;

#[test]
fn every_key_names_its_target() {
    let id = Uuid::from_u128(7);
    let cases = [
        (keys::BACK.to_string(), Some(Target::Back)),
        (keys::SEND.to_string(), Some(Target::Send)),
        (
            keys::COMPOSER.to_string(),
            Some(Target::Field(Field::Composer)),
        ),
        (keys::desktop(id), Some(Target::Desktop(id))),
        (
            keys::channel("c:1"),
            Some(Target::Channel("c:1".to_string())),
        ),
        (keys::allow("r1"), Some(Target::Allow("r1".to_string()))),
        (keys::deny("r1"), Some(Target::Deny("r1".to_string()))),
        ("desktop:not-a-uuid".to_string(), None),
        (keys::TIMELINE.to_string(), None),
    ];
    for (key, target) in cases {
        assert_eq!(keys::target(&key), target, "{key}");
    }
}

fn session() -> Session {
    let at = Utc.with_ymd_and_hms(2030, 1, 2, 3, 4, 5).unwrap();
    Session::from(ZidSession {
        access_token: "access-secret".into(),
        refresh_token: "refresh-secret".into(),
        session_id: "s-1".into(),
        machine_id: "m-1".into(),
        identity_id: "identity-1".into(),
        email: "ada@example.com".into(),
        expires_at: at,
        created_at: at,
    })
}

#[test]
fn a_kept_zid_session_reads_back_whole_and_is_forgotten() {
    let session = session();
    let read = decode(&encode(&session)).unwrap();
    assert_eq!(read.token(), "access-secret");
    assert_eq!(read.zid().refresh_token, "refresh-secret");
    assert_eq!(read.zid().session_id, "s-1");
    assert_eq!(read.zid().expires_at, session.zid().expires_at);
    assert_eq!(
        (read.identity(), read.name()),
        ("identity-1", "ada@example.com")
    );
    let store = MemoryStore::default();
    assert!(store.load().is_none());
    store.save(&session);
    assert_eq!(
        store.load().map(|s| s.zid().session_id.clone()).as_deref(),
        Some("s-1")
    );
    store.clear();
    assert!(store.load().is_none());
}

#[test]
fn an_old_zos_record_or_a_tokenless_one_reads_as_nothing() {
    assert!(decode("not json").is_none());
    assert!(decode(r#"{"token":"zos-token","name":"Ada"}"#).is_none());
    let mut blank = session().zid().clone();
    blank.refresh_token.clear();
    assert!(decode(&serde_json::to_string(&blank).unwrap()).is_none());
}

#[test]
fn debug_hides_the_tokens() {
    let shown = format!("{:?}", session());
    assert!(!shown.contains("secret"), "{shown}");
    assert!(shown.contains("identity-1"), "{shown}");
}
