use super::*;

fn output(ok: bool, stdout: &str) -> git::GitOutput {
    git::GitOutput {
        ok,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

#[test]
fn a_stale_lease_means_this_queue_no_longer_owns_the_landing() {
    let said = "To origin\n!\tabc:refs/heads/main\t[rejected] (atomic push failed)\n\
                !\tdef:refs/aura-queue/lease\t[rejected] (stale info)\nDone";
    assert_eq!(fenced_outcome(&output(false, said)), Some(Fenced::NotOwner));
}

#[test]
fn a_target_that_moved_is_tried_again() {
    let said = "To origin\n!\tabc:refs/heads/main\t[rejected] (non-fast-forward)\n\
                !\tdef:refs/aura-queue/lease\t[rejected] (atomic push failed)\nDone";
    assert_eq!(fenced_outcome(&output(false, said)), Some(Fenced::Moved));
    assert_eq!(fenced_outcome(&output(true, "")), Some(Fenced::Pushed));
    assert_eq!(fenced_outcome(&output(false, "fatal: no remote")), None);
}

#[test]
fn a_lease_record_round_trips_through_its_commit_message() {
    let record = LeaseRecord {
        owner: "runner:aura-queue-o-r".to_string(),
        epoch: 7,
        expires_at: DateTime::parse_from_rfc3339("2026-11-29T05:10:00Z")
            .unwrap()
            .with_timezone(&Utc),
    };
    let text = serde_json::to_string(&record).unwrap();
    assert_eq!(serde_json::from_str::<LeaseRecord>(&text).unwrap(), record);
}

#[test]
fn an_unreadable_lease_expires_a_ttl_after_its_commit() {
    let ttl = Duration::minutes(10);
    let record = record_of("1764400000\nnot a lease\n", "abc", ttl);
    assert_eq!(record.owner, UNREADABLE_OWNER);
    assert_eq!(record.epoch, 0);
    assert_eq!(
        record.expires_at,
        DateTime::from_timestamp(1_764_400_000, 0).unwrap() + ttl
    );
    let fine = LeaseRecord {
        owner: "hub:h1".to_string(),
        epoch: 3,
        expires_at: DateTime::from_timestamp(1_764_400_600, 0).unwrap(),
    };
    let said = format!("1764400000\n{}\n", serde_json::to_string(&fine).unwrap());
    assert_eq!(record_of(&said, "def", ttl), fine);
}
