//! A prompt replays from the record as from whom the harness said: the
//! chat heads it, and the Record panel names it, by its origin.

use super::*;
use aura_core_types::{PromptOrigin, PromptPayload};

fn prompt_tx(agent: AgentId, text: &str, origin: Option<PromptOrigin>) -> Transaction {
    let payload = PromptPayload::new(text).from_origin(origin).to_bytes();
    Transaction::new_chained(agent, TransactionType::UserPrompt, payload, None)
}

#[test]
fn prompts_replay_from_their_true_senders() {
    let agent = AgentId::generate();
    let coo = PromptOrigin::agent(Some("ab".into()), "COO7", "coordinator");
    let screenshot = "6 messages arrived while you worked. Handle each one, then carry on \
                      with your task.\n\nCOO7: PQ\n(inbox message 3a from COO7, coordinator)\n\nGo.";
    let cases = [
        (
            prompt_tx(agent, "fix it", Some(PromptOrigin::User)),
            PromptOrigin::User,
            "USER",
        ),
        (prompt_tx(agent, "COO7: PQ", Some(coo.clone())), coo, "COO7"),
        (
            prompt_tx(agent, "Harness notice:\nN", Some(PromptOrigin::Harness)),
            PromptOrigin::Harness,
            "HARNESS",
        ),
        // An older record kept no origin: the digest of the screenshot is
        // still the harness's.
        (
            prompt_tx(agent, screenshot, None),
            PromptOrigin::Harness,
            "HARNESS",
        ),
        // The user's text that looks like a notice is the user's when the
        // record says so.
        (
            prompt_tx(agent, "Harness notice:\nhi", Some(PromptOrigin::User)),
            PromptOrigin::User,
            "USER",
        ),
    ];
    for (tx, origin, sender) in cases {
        let shown = history_message(&tx).expect("a chat message");
        assert_eq!(shown.origin.as_ref(), Some(&origin), "{}", shown.content);
        let entry = RecordEntry::builder(1, tx.clone()).build();
        let summary = build_record_summary(1, &tx, &entry, "12:00:00".into());
        assert_eq!(summary.sender, sender, "{}", shown.content);
    }
}
