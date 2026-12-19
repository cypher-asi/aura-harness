use super::*;
use chrono::Utc;

fn session(identity: &str) -> ZidSession {
    ZidSession {
        access_token: "a".into(),
        refresh_token: "r".into(),
        session_id: "s".into(),
        machine_id: "m".into(),
        identity_id: identity.into(),
        email: "someone@example.invalid".into(),
        expires_at: Utc::now(),
        created_at: Utc::now(),
    }
}

#[test]
fn only_a_dedicated_folder_is_accepted() {
    let user = tempfile::tempdir().unwrap();
    let inside = user.path().join("smoke");
    std::fs::create_dir(&inside).unwrap();
    let own = tempfile::tempdir().unwrap();
    assert!(check_home(own.path(), Some(user.path())).is_ok());
    assert!(check_home(own.path(), None).is_ok());
    assert!(matches!(
        check_home(user.path(), Some(user.path())),
        Err(SmokeError::UsersHome(_))
    ));
    assert!(matches!(
        check_home(&inside, Some(user.path())),
        Err(SmokeError::UsersHome(_))
    ));
    let parent = user.path().parent().unwrap();
    assert!(matches!(
        check_home(parent, Some(user.path())),
        Err(SmokeError::UsersHome(_))
    ));
    let gone = own.path().join("missing");
    assert!(matches!(
        check_home(&gone, None),
        Err(SmokeError::NoHome(_))
    ));
}

#[test]
fn any_signed_in_account_runs_unless_one_is_pinned() {
    let me = session("me");
    for unpinned in [None, Some(""), Some("  ")] {
        assert!(check_account(unpinned, Some(&me)).is_ok(), "{unpinned:?}");
    }
    assert!(check_account(Some("me"), Some(&me)).is_ok());
    assert!(matches!(
        check_account(Some("someone-else"), Some(&me)),
        Err(SmokeError::WrongAccount { .. })
    ));
    for pinned in [None, Some("me")] {
        assert!(matches!(
            check_account(pinned, None),
            Err(SmokeError::NotSignedIn)
        ));
    }
}

#[test]
fn the_account_may_already_have_machines_but_the_launched_one_is_new() {
    let before = ["aura-vm-a".to_owned(), "aura-vm-a-1".to_owned()];
    assert!(check_new(&before, "aura-vm-a-2").is_ok());
    assert!(check_new(&[], "aura-vm-a").is_ok());
    let error = check_new(&before, "aura-vm-a-1").unwrap_err();
    assert!(!error.is_refusal());
    assert!(error.to_string().contains("aura-vm-a-1"), "{error}");
}

#[test]
fn only_the_launched_machine_must_be_gone() {
    let kept = ["aura-vm-a".to_owned(), "aura-vm-a-1".to_owned()];
    assert!(check_gone(&kept, "aura-vm-a-2").is_ok());
    let error = check_gone(&kept, "aura-vm-a-1").unwrap_err();
    assert!(error.to_string().contains("still listed"), "{error}");
}

#[test]
fn guards_refuse_and_steps_fail() {
    assert!(SmokeError::NotSignedIn.is_refusal());
    assert!(SmokeError::NoLaunches.is_refusal());
    let failed = SmokeError::Check {
        step: "probe",
        what: "x".into(),
    };
    assert!(!failed.is_refusal());
    let after = SmokeError::AfterLaunch {
        machine: "aura-vm-a-2".into(),
        failure: Box::new(failed),
        cleaned: true,
    };
    assert!(!after.is_refusal());
    assert!(after
        .to_string()
        .contains("destroyed its machine aura-vm-a-2"));
}

#[test]
fn an_uncleaned_machine_is_named_for_the_user() {
    let after = SmokeError::AfterLaunch {
        machine: "aura-vm-a-2".into(),
        failure: Box::new(SmokeError::Check {
            step: "probe",
            what: "no answer".into(),
        }),
        cleaned: false,
    };
    let text = after.to_string();
    assert!(text.starts_with("probe: no answer; "), "{text}");
    assert!(text.contains("aura-vm-a-2 may still exist"), "{text}");
}
