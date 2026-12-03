use super::*;

#[test]
fn test_message_creation() {
    let msg = Message::new(MessageRole::User, "Hello, world!");
    assert_eq!(msg.role(), MessageRole::User);
    assert_eq!(msg.content(), "Hello, world!");
}

#[test]
fn test_message_streaming() {
    let mut msg = Message::new(MessageRole::Assistant, "");
    assert!(!msg.is_streaming);
    msg.set_streaming(true);
    assert!(msg.is_streaming);
}

#[test]
fn test_version_changes_with_content_and_differs_per_clone() {
    let mut msg = Message::new(MessageRole::Assistant, "Hello");
    let before = msg.version();
    msg.append("!");
    assert_ne!(msg.version(), before);
    assert_ne!(msg.clone().version().0, msg.version().0);
}

#[test]
fn test_message_append() {
    let mut msg = Message::new(MessageRole::Assistant, "Hello");
    msg.append(", world!");
    assert_eq!(msg.content(), "Hello, world!");
}

#[test]
fn a_harness_notice_reads_short_but_keeps_its_full_text() {
    let text = "Harness notice:\nMerge queue changes since the last notice:\n\
                - q1 landed: RUS1 aura/a (merge 1a2b3c4d)\n\
                <queue_landed branch=\"aura/a\" merge=\"1a2b3c4d5e6f\"/>\n\n\
                Update your status from these if you track it.";
    let msg = Message::new(MessageRole::User, text);
    assert_eq!(
        msg.harness_notice(),
        Some(vec![
            "Merge queue: q1 landed: RUS1 aura/a (merge 1a2b3c4d)".to_string()
        ])
    );
    assert_eq!(msg.content(), text, "what the message holds is unchanged");

    assert_eq!(
        Message::new(MessageRole::User, "Fix it").harness_notice(),
        None
    );
    assert_eq!(
        Message::new(MessageRole::System, text).harness_notice(),
        None
    );
    let inbox = "Harness notice:\nRUS4 replied: Parser\n(inbox reply 9 from RUS4, x)\nDone.";
    assert_eq!(
        Message::new(MessageRole::User, inbox).harness_notice(),
        None
    );
}
