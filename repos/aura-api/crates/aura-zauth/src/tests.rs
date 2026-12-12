use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// An identity that accepts `good` as `user-1` and counts its calls.
struct Fixed {
    calls: Arc<AtomicUsize>,
    answer: Result<(), AuthError>,
}

#[async_trait]
impl Identity for Fixed {
    async fn user(&self, token: &str) -> Result<ZosUserId, AuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.answer.clone()?;
        if token == "good" {
            ZosUserId::new("user-1").ok_or(AuthError::Refused)
        } else {
            Err(AuthError::Refused)
        }
    }
}

fn authenticator(
    ttl: Duration,
    answer: Result<(), AuthError>,
) -> (Authenticator, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let identity = Fixed {
        calls: Arc::clone(&calls),
        answer,
    };
    (Authenticator::new(Box::new(identity), ttl), calls)
}

#[tokio::test]
async fn an_accepted_sign_in_is_remembered_for_the_ttl() {
    let (auth, calls) = authenticator(Duration::from_secs(60), Ok(()));
    let start = Instant::now();
    for _ in 0..3 {
        assert_eq!(
            auth.check_at("good", start).await.unwrap().user.as_str(),
            "user-1"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    auth.check_at("good", start + Duration::from_secs(60))
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2, "asked again after the TTL");
}

#[tokio::test]
async fn a_zero_ttl_asks_every_time() {
    let (auth, calls) = authenticator(Duration::ZERO, Ok(()));
    let now = Instant::now();
    auth.check_at("good", now).await.unwrap();
    auth.check_at("good", now).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn refusals_and_failures_are_not_remembered() {
    let (auth, calls) = authenticator(Duration::from_secs(60), Ok(()));
    let now = Instant::now();
    for _ in 0..2 {
        assert_eq!(auth.check_at("bad", now).await, Err(AuthError::Refused));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let down = Err(AuthError::Unavailable("down".into()));
    let (auth, calls) = authenticator(Duration::from_secs(60), down);
    for _ in 0..2 {
        assert!(matches!(
            auth.check_at("good", now).await,
            Err(AuthError::Unavailable(_))
        ));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_blank_user_id_is_no_user() {
    assert!(ZosUserId::new(" ").is_none());
    assert_eq!(ZosUserId::new("u").unwrap().to_string(), "u");
}

#[test]
fn a_sign_in_is_fresh_only_within_its_window() {
    let at = |authenticated_at| SignIn {
        authenticated_at,
        ..SignIn::of(ZosUserId::new("u").unwrap())
    };
    let now = 1_800_000_000;
    assert!(at(Some(now - 600)).is_fresh(600, now));
    assert!(!at(Some(now - 601)).is_fresh(600, now));
    assert!(at(Some(now + 60)).is_fresh(600, now), "clock skew");
    assert!(!at(Some(now + 61)).is_fresh(600, now), "from the future");
    assert!(!at(None).is_fresh(600, now), "no time is never fresh");
}

#[tokio::test]
async fn an_identity_with_only_a_user_signs_in_without_a_session() {
    let (auth, _) = authenticator(Duration::from_secs(60), Ok(()));
    let sign_in = auth.check_sign_in("good").await.unwrap();
    assert_eq!(sign_in, SignIn::of(ZosUserId::new("user-1").unwrap()));
}
