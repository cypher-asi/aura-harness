#![allow(clippy::unwrap_used)]

use super::view::{holder_is, lease_json};
use super::{lease_definition, reason_of, release_definition};
use crate::event_loop::factory::service::lease::ChannelLease;
use aura_exec_merge_queue::lease::{LeaseRecord, LeaseTimes};
use aura_exec_merge_queue::{ClaimNote, ClaimState, EntryId, LeaseRelease};
use chrono::{DateTime, Duration, Utc};
use serde_json::json;

const OWN: &str = "hub:aaaa-new:32e989ef95318f4c";

fn at(minute: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-20T00:30:00Z")
        .map(|at| at.with_timezone(&Utc))
        .unwrap()
        + Duration::minutes(minute)
}

/// The lease of `holder` renewed at minute `renewed`, read at `now`.
fn read(holder: &str, renewed: i64, now: i64) -> ChannelLease {
    let times = LeaseTimes {
        ttl: Duration::minutes(10),
        ..LeaseTimes::default()
    };
    ChannelLease {
        own_owner: OWN.to_string(),
        revision: Some("reviewed".into()),
        found: Ok(Some(LeaseRecord {
            owner: holder.to_string(),
            epoch: 7,
            expires_at: at(renewed) + times.ttl,
        })),
        times,
        now: at(now),
        testing: Vec::new(),
        claims: Some(ClaimNote {
            state: ClaimState::LeaseHeld {
                holder: holder.to_string(),
                until: at(renewed) + times.ttl,
            },
            at: at(now),
            since: at(renewed + 1),
        }),
        runner: None,
        releases: Vec::new(),
    }
}

#[test]
fn the_holder_is_named_from_this_hub() {
    let cases = [
        (OWN, "this_hub"),
        ("hub:5b721765-old:32e989ef95318f4c", "hub_other_session"),
        ("hub:5b721765-old:0123456789abcdef", "other_hub"),
        ("runner:aura-queue-8ca3", "cloud_runner"),
        ("unreadable", "unreadable"),
        ("someone", "other"),
    ];
    for (holder, is) in cases {
        assert_eq!(holder_is(holder, OWN), is, "{holder}");
    }
}

#[test]
fn a_stale_lease_reads_releasable_with_its_times() {
    let holder = "hub:5b721765-old:32e989ef95318f4c";
    let answer = lease_json(&read(holder, 5, 16));
    let lease = &answer["lease"];
    assert_eq!(lease["holder"], holder);
    assert_eq!(lease["holder_is"], "hub_other_session");
    assert_eq!(lease["epoch"], 7);
    assert_eq!(lease["renewed_at"], "2026-12-20T00:35:00+00:00");
    assert_eq!(lease["expires_at"], "2026-12-20T00:45:00+00:00");
    assert_eq!(lease["free_from"], "2026-12-20T00:47:00+00:00");
    assert_eq!(lease["minutes_since_renewal"], 11);
    assert_eq!(
        (&lease["standing"], &lease["alive"]),
        (&json!("stale"), &json!(false))
    );
    assert_eq!(answer["releasable"], true);
    assert!(answer["why_not"].is_null());
    assert_eq!(
        answer["waiting_on_holder_since"],
        "2026-12-20T00:36:00+00:00"
    );
    assert_eq!(answer["processor"]["state"], "lease_held");
}

#[test]
fn a_live_lease_reads_alive_and_says_why_it_is_not_released() {
    let mut live = read("runner:aura-queue-8ca3", 5, 6);
    live.testing = vec![EntryId::new("q1743")];
    let answer = lease_json(&live);
    assert_eq!(answer["lease"]["standing"], "live");
    assert_eq!(answer["lease"]["alive"], true);
    assert_eq!(answer["releasable"], false);
    let why = answer["why_not"].as_str().unwrap();
    assert!(why.contains("is alive"), "{why}");
    assert!(why.contains("q1743 is under test"), "{why}");
    assert_eq!(answer["testing"], json!(["q1743"]));
}

#[test]
fn no_lease_or_an_unreadable_remote_is_said_so() {
    let mut none = read(OWN, 0, 0);
    none.found = Ok(None);
    let answer = lease_json(&none);
    assert!(answer["lease"].is_null());
    assert_eq!(answer["releasable"], false);
    assert!(answer["why_not"]
        .as_str()
        .unwrap()
        .contains("no landing lease"));

    let mut failed = read(OWN, 0, 0);
    failed.found = Err("timed out".to_string());
    let answer = lease_json(&failed);
    assert_eq!(answer["error"], "timed out");
    assert!(answer["why_not"]
        .as_str()
        .unwrap()
        .contains("can't be read"));
}

#[test]
fn releases_are_listed_newest_first() {
    let mut read = read(OWN, 0, 0);
    for n in 1..=2 {
        read.releases.push(LeaseRelease {
            by: "COO2".to_string(),
            reason: format!("release {n}"),
            at: at(n),
            holder: "hub:x:y".to_string(),
            epoch: n.unsigned_abs(),
            renewed_at: at(0),
            expires_at: at(10),
        });
    }
    let answer = lease_json(&read);
    assert_eq!(answer["releases"][0]["reason"], "release 2");
    assert_eq!(answer["releases"][1]["by"], "COO2");
}

#[test]
fn a_release_needs_a_reason_and_the_read_takes_no_arguments() {
    assert_eq!(
        reason_of(&json!({"reason": "  cut off  "})).as_deref(),
        Some("cut off")
    );
    assert_eq!(reason_of(&json!({"reason": " "})), None);
    assert_eq!(reason_of(&json!({})), None);
    assert_eq!(release_definition().name, "queue_release_lease");
    assert_eq!(lease_definition().name, "queue_lease");
}

#[test]
fn legacy_grant_never_reports_a_future_heartbeat_or_allows_early_release() {
    let mut legacy = read("hub:previous", 0, 1);
    legacy.times = LeaseTimes::default();
    let answer = lease_json(&legacy);
    let lease = &answer["lease"];
    assert_eq!(lease["renewal_basis"], "unknown");
    assert!(lease["renewed_at"].is_null());
    assert!(lease["minutes_since_renewal"].is_null());
    assert_eq!(lease["standing"], "live");
    assert_eq!(answer["releasable"], false);
    assert!(answer["why_not"]
        .as_str()
        .unwrap()
        .contains("renewal time unknown"));
    legacy.now = at(11);
    let later = lease_json(&legacy);
    assert_eq!(later["lease"]["renewal_basis"], "reader_ttl_estimate");
    assert_eq!(later["releasable"], false);
    legacy.now = at(12);
    assert_eq!(lease_json(&legacy)["lease"]["standing"], "expired");
}
