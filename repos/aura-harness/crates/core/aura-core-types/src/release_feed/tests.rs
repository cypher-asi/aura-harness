use super::*;

fn record(sha: &str, landed_ms: u64) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: sha.to_string(),
        landed_ms,
        repo: "github.com/cypher-asi/aura-harness".to_string(),
        target: "main".to_string(),
        kind: ReleaseKind::Feature,
        title: "Channels show their active agents".to_string(),
        summary: "Each channel row counts the agents at work.".to_string(),
        area: "channels".to_string(),
        pr: Some(42),
        branch: Some("aura/active-count-rus431".to_string()),
        author: Some("RUS431".to_string()),
        entry: Some("q900".to_string()),
        classified: Classification::Fallback {
            reason: "backfill".to_string(),
        },
        reclassify: Some(Reclassify {
            attempts: 0,
            due_ms: 5,
        }),
    }
}

#[test]
fn every_kind_reads_back_from_its_label_and_its_json() {
    for kind in ReleaseKind::ALL {
        assert_eq!(kind.label().parse::<ReleaseKind>(), Ok(kind));
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(json, format!("\"{}\"", kind.label()));
        assert_eq!(serde_json::from_str::<ReleaseKind>(&json).unwrap(), kind);
    }
}

#[test]
fn other_names_of_a_kind_are_read_and_unknown_ones_refused() {
    let cases = [
        ("feat", ReleaseKind::Feature),
        (" Bugfix ", ReleaseKind::Fix),
        ("PERFORMANCE", ReleaseKind::Perf),
        ("test", ReleaseKind::Tests),
        ("documentation", ReleaseKind::Docs),
        ("ci", ReleaseKind::Chore),
    ];
    for (text, kind) in cases {
        assert_eq!(text.parse::<ReleaseKind>(), Ok(kind), "{text}");
    }
    assert!("style".parse::<ReleaseKind>().is_err());
}

#[test]
fn a_record_round_trips_through_json() {
    let fallback = record("abc123", 1_700_000_000_000);
    let back: ReleaseRecord =
        serde_json::from_str(&serde_json::to_string(&fallback).unwrap()).unwrap();
    assert_eq!(back, fallback);
    assert!(!back.is_classified());

    let mut classified = fallback;
    classified.classified = Classification::Llm {
        model: "claude-haiku-4-5".to_string(),
        at_ms: 7,
    };
    classified.reclassify = None;
    classified.pr = None;
    let json = serde_json::to_string(&classified).unwrap();
    assert!(json.contains("\"by\":\"llm\""), "{json}");
    assert!(
        !json.contains("reclassify") && !json.contains("\"pr\""),
        "{json}"
    );
    let back: ReleaseRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(back, classified);
    assert!(back.is_classified());
}

#[test]
fn a_query_and_a_page_round_trip_and_the_limit_is_bounded() {
    let query = ReleaseFeedQuery {
        kind: Some(ReleaseKind::Fix),
        before: Some(record("abc", 9).cursor()),
        limit: 10,
    };
    let back: ReleaseFeedQuery =
        serde_json::from_str(&serde_json::to_string(&query).unwrap()).unwrap();
    assert_eq!(back, query);

    let bare: ReleaseFeedQuery = serde_json::from_str("{}").unwrap();
    assert_eq!(bare, ReleaseFeedQuery::default());
    assert_eq!(bare.page_len(), DEFAULT_PAGE as usize);
    let huge = ReleaseFeedQuery {
        limit: 10_000,
        ..ReleaseFeedQuery::default()
    };
    assert_eq!(huge.page_len(), MAX_PAGE as usize);
    let zero = ReleaseFeedQuery {
        limit: 0,
        ..ReleaseFeedQuery::default()
    };
    assert_eq!(zero.page_len(), 1);

    let page = ReleaseFeedPage {
        records: vec![record("b", 2), record("a", 1)],
        next: Some(record("a", 1).cursor()),
    };
    let back: ReleaseFeedPage =
        serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
    assert_eq!(back, page);
}
