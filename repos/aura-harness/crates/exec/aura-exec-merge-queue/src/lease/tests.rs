use super::*;
use git::GitOutput;

/// How a fenced push on the target's lease went.
fn fenced_outcome(pushed: &GitOutput) -> Option<Fenced> {
    super::fenced::fenced_outcome(pushed, LEASE_REF)
}

#[test]
fn a_lanes_push_is_fenced_on_its_own_lease_alone() {
    let lane = lane_lease_ref("ui-1");
    assert_eq!(lane, "refs/aura-queue/leases/ui-1");
    let said = format!(
        "To origin\n!\tabc:refs/heads/aura-lane/ui-1\t[rejected] (atomic push failed)\n\
         !\tdef:{lane}\t[rejected] (stale info)\nDone"
    );
    let pushed = output(false, &said);
    assert_eq!(
        super::fenced::fenced_outcome(&pushed, &lane),
        Some(Fenced::NotOwner)
    );
    // The target's lease going stale says nothing of a lane's.
    let main = "To origin\n!\tdef:refs/aura-queue/lease\t[rejected] (stale info)\nDone";
    assert_ne!(
        super::fenced::fenced_outcome(&output(false, main), &lane),
        Some(Fenced::NotOwner)
    );
    let lease = RemoteLease::new(
        PathBuf::from("/r"),
        "origin",
        "lane:a",
        LeaseTimes::default(),
    )
    .on_ref(&lane);
    assert_eq!(lease.lease_ref(), lane);
}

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
fn a_lease_taken_while_the_push_was_under_way_lands_nothing() {
    let said = GitOutput {
        ok: false,
        stdout: "To origin\n!\tdef:refs/aura-queue/lease\t[remote rejected] (atomic transaction failed)\n\
                 !\tabc:refs/heads/main\t[remote rejected] (atomic transaction failed)\nDone"
            .to_string(),
        stderr: "remote: error: cannot lock ref 'refs/aura-queue/lease': is at 1 but expected 2\n\
                 error: failed to push some refs to 'origin'"
            .to_string(),
    };
    assert_eq!(fenced_outcome(&said), Some(Fenced::NotOwner));
    let moved = GitOutput {
        stderr: "remote: error: cannot lock ref 'refs/heads/main': is at 1 but expected 2"
            .to_string(),
        ..said
    };
    assert_eq!(fenced_outcome(&moved), Some(Fenced::Moved));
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
fn a_ref_the_remote_refused_without_a_reason_is_tried_again() {
    // q979 on 2026-12-04, as the runner's push printed it.
    let said = GitOutput {
        ok: false,
        stdout: "To https://github.com/o/r.git\n \
                 \td93d3d5:refs/heads/main\tbbf3472..d93d3d5\n\
                 !\tad613ad:refs/aura-queue/lease\t[remote rejected] (failed)\nDone"
            .to_string(),
        stderr: "error: failed to push some refs to 'https://github.com/o/r.git'".to_string(),
    };
    assert_eq!(fenced_outcome(&said), Some(Fenced::Moved));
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
