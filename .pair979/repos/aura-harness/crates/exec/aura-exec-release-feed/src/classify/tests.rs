use super::*;

#[test]
fn a_plain_or_fenced_answer_is_read() {
    let plain = r#"{"kind":"fix","title":"Scroll keeps its place.","summary":"The chat no longer jumps.","area":"Chat"}"#;
    let fenced = format!("Here it is:\n```json\n{plain}\n```\n");
    for reply in [plain.to_string(), fenced] {
        let note = parse_reply(&reply).unwrap();
        assert_eq!(note.kind, ReleaseKind::Fix);
        assert_eq!(note.title, "Scroll keeps its place");
        assert_eq!(note.summary, "The chat no longer jumps.");
        assert_eq!(note.area, "chat");
    }
}

#[test]
fn another_name_of_a_kind_is_read() {
    let reply = r#"{"kind":"feat","title":"T","summary":"S.","area":"a"}"#;
    assert_eq!(parse_reply(reply).unwrap().kind, ReleaseKind::Feature);
}

#[test]
fn answers_that_break_a_rule_are_invalid() {
    let long_title = "t".repeat(MAX_TITLE + 1);
    let cases = [
        "I can't classify that.".to_string(),
        r#"{"kind":"style","title":"T","summary":"S","area":"a"}"#.to_string(),
        r#"{"kind":"fix","title":"","summary":"S","area":"a"}"#.to_string(),
        r#"{"kind":"fix","title":"T","area":"a"}"#.to_string(),
        format!(r#"{{"kind":"fix","title":"{long_title}","summary":"S","area":"a"}}"#),
        r#"{"kind":"fix","title":"T","summary":"S","area":"   "}"#.to_string(),
    ];
    for reply in cases {
        assert!(
            matches!(parse_reply(&reply), Err(ClassifyError::Invalid(_))),
            "{reply}"
        );
    }
}

#[test]
fn a_fallback_reason_never_carries_the_reply() {
    let reason = ClassifyError::Unavailable("secret token xyz".to_string()).reason();
    assert_eq!(reason, "model failed");
    assert_eq!(ClassifyError::TimedOut(45).reason(), "model timed out");
}
