use crate::keys::{self, Field, Target};
use crate::store::{decode, encode, MemoryStore, SessionStore};
use crate::zos::Session;
use uuid::Uuid;
use zeroize::Zeroizing;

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

#[test]
fn a_kept_session_reads_back_and_is_forgotten() {
    let session = Session {
        token: Zeroizing::new("token".to_string()),
        name: "Ada".to_string(),
    };
    let read = decode(&encode(&session)).unwrap();
    assert_eq!((read.token.as_str(), read.name.as_str()), ("token", "Ada"));
    assert!(decode("not json").is_none());
    let store = MemoryStore::default();
    assert!(store.load().is_none());
    store.save(&session);
    assert_eq!(store.load().map(|s| s.name), Some("Ada".to_string()));
    store.clear();
    assert!(store.load().is_none());
    assert!(
        !format!("{session:?}").contains("token"),
        "Debug hides the token"
    );
}
