//! A turn compacts once, keeps only a pass worth rewriting the cached
//! history for, and counts the context on the provider's scale after it.

use super::super::tests::env_lock;
use super::super::{compact_if_needed, heuristic_context_tokens, CompactionOutcome};
use crate::agent_loop::{AgentLoopConfig, LoopState};
use aura_model::Message;

fn config() -> AgentLoopConfig {
    AgentLoopConfig {
        max_context_tokens: Some(200_000),
        compaction_trigger: Some(0.70),
        ..AgentLoopConfig::for_agent("claude-test-model")
    }
}

/// A first message, then `pairs` exchanges, each reply `reply_chars` long.
fn history(pairs: usize, reply_chars: usize) -> Vec<Message> {
    let mut messages = vec![Message::user("start")];
    for i in 0..pairs {
        messages.push(Message::assistant(format!(
            "{i} {}",
            "r".repeat(reply_chars)
        )));
        messages.push(Message::user(format!("next {i}")));
    }
    messages
}

fn json(state: &LoopState) -> String {
    serde_json::to_string(&*state.messages).unwrap()
}

#[test]
fn a_pass_that_cuts_little_is_undone_and_summarizes_instead() {
    let _guard = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let config = config();
    let mut messages = history(40, 700);
    messages[3] = Message::assistant("r".repeat(1_000));
    let mut state = LoopState::new(&config, messages);
    // The provider counts more than `chars / 4`: past the trigger.
    state.last_context_tokens_estimate = Some(150_000);
    let before = json(&state);

    let outcome = compact_if_needed(&config, &mut state, &[], 1);

    assert!(
        matches!(outcome, CompactionOutcome::NeedsSummary(_)),
        "{outcome:?}"
    );
    assert_eq!(
        json(&state),
        before,
        "the history the provider cached is left byte for byte the same"
    );
}

#[test]
fn a_turn_compacts_once_until_its_window_is_nearly_full() {
    let _guard = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let config = config();
    let mut state = LoopState::new(&config, history(40, 10_000));
    state.last_context_tokens_estimate = Some(150_000);
    let before_chars = state.messages.chars();

    let first = compact_if_needed(&config, &mut state, &[], 1);

    assert!(matches!(first, CompactionOutcome::Applied(_)), "{first:?}");
    let after_chars = state.messages.chars();
    let fixed = config.system_prompt.len();
    let scaled = 150_000 * (fixed + after_chars) as u64 / (fixed + before_chars) as u64;
    assert!(scaled > heuristic_context_tokens(&state.messages));
    assert_eq!(
        state.last_context_tokens_estimate,
        Some(scaled),
        "the estimate is the provider's count cut in proportion, not `chars / 4`"
    );

    let compacted = json(&state);
    state.last_context_tokens_estimate = Some(150_000);
    let again = compact_if_needed(&config, &mut state, &[], 2);
    assert!(matches!(again, CompactionOutcome::None), "{again:?}");
    assert_eq!(
        json(&state),
        compacted,
        "a second pass in the turn rewrites nothing"
    );

    state.last_context_tokens_estimate = Some(175_000);
    let full = compact_if_needed(&config, &mut state, &[], 3);
    assert!(
        !matches!(full, CompactionOutcome::None),
        "a nearly full window compacts again: {full:?}"
    );
}
