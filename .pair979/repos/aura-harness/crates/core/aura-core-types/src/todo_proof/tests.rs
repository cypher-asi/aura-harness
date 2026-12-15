use super::*;

#[test]
fn a_report_that_shipped_a_branch_or_needed_none_is_verified() {
    assert!(TodoProof::reported(Some(vec![])).is_verified());
    assert!(TodoProof::Marked.is_verified());
    assert!(!TodoProof::reported(None).is_verified(), "unread");
    let shipped = TodoProof::reported(Some(vec!["aura/fix-rus1".into()]));
    assert_eq!(
        shipped,
        TodoProof::Shipped {
            branches: vec!["aura/fix-rus1".into()]
        }
    );
    assert!(shipped.is_verified(), "done on its push");
    assert!(shipped.names("aura/fix-rus1"));
    assert_eq!(
        shipped.clone().landed("aura/other", "abc"),
        shipped,
        "another branch's landing"
    );
    let landed = shipped.landed("aura/fix-rus1", "abc");
    assert_eq!(
        landed,
        TodoProof::Landed {
            merge: "abc".into()
        }
    );
    assert!(landed.is_verified());
    assert!(
        !landed.names("aura/fix-rus1"),
        "landed: no merge to wait on"
    );
}

#[test]
fn an_old_report_naming_pushes_reads_as_shipped() {
    let old: TodoProof =
        serde_json::from_str(r#"{"kind":"reported","pushed":["aura/a"]}"#).unwrap();
    assert!(old.is_verified());
    assert!(old.names("aura/a"));
    assert_eq!(
        old.landed("aura/a", "m"),
        TodoProof::Landed { merge: "m".into() }
    );
}

#[test]
fn a_proof_round_trips_through_json() {
    for proof in [
        TodoProof::Reported {
            pushed: Some(vec![]),
        },
        TodoProof::Reported { pushed: None },
        TodoProof::Shipped {
            branches: vec!["aura/a".into()],
        },
        TodoProof::Landed {
            merge: "abc".into(),
        },
        TodoProof::Marked,
    ] {
        let json = serde_json::to_string(&proof).unwrap();
        assert_eq!(serde_json::from_str::<TodoProof>(&json).unwrap(), proof);
    }
    assert_eq!(
        serde_json::to_string(&TodoProof::Shipped {
            branches: vec!["aura/a".into()]
        })
        .unwrap(),
        r#"{"kind":"shipped","branches":["aura/a"]}"#
    );
    let old: TodoProof = serde_json::from_str(r#"{"kind":"reported"}"#).unwrap();
    assert!(
        !old.is_verified(),
        "a report that named no pushes proves nothing"
    );
}
