//! The last block of a channel member's card: the models its session
//! used, its tokens, its cost, how long its session has run, and its repo
//! and branch; and what the card says while those aren't known.

use super::member_card::{app, for_agent, hovering, zode};
use crate::events::{SessionTotals, UiCommand};
use crate::workspace::WorkspaceView;

/// `RUS433`'s row placed in `aura/member-card` of `cypher-asi/aura-harness`.
fn placed() -> UiCommand {
    let mut channels = zode(Vec::new());
    if let UiCommand::SetChannels(channels) = &mut channels {
        channels[0].members[1].workspace = Some(WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some("aura/member-card".into()),
            folder: Some("/work/aura".into()),
        });
    }
    channels
}

/// `RUS433`'s session, started 72 minutes ago, with what it used.
fn totals() -> UiCommand {
    let started_ms = aura_core_types::time::now_ms() - 72 * 60_000;
    for_agent(
        "m1",
        UiCommand::SetSessionTotals(SessionTotals {
            calls: 9,
            input_tokens: 12_400,
            output_tokens: 3_100,
            cache_read_tokens: 1_200_000,
            cache_write_tokens: 84_000,
            cost_usd: Some(1.24),
            models: vec!["claude-opus-4-1".into()],
            started_ms: Some(started_ms),
            ..SessionTotals::default()
        }),
    )
}

#[test]
fn a_member_at_work_shows_its_model_tokens_cost_session_and_branch() {
    let mut app = app();
    app.process_command(placed());
    app.process_command(totals());
    let (screen, card) = hovering(&mut app, "RUS433");
    for text in [
        "Model    claude-opus-4-1",
        "Tokens   12.4k in · 3.1k out",
        "Cache    1.2M read · 84.0k write",
        "Cost     $1.24",
        "Session  1h 12m",
        "Repo     cypher-asi/aura-harness",
        "Branch   aura/member-card",
    ] {
        assert!(card.contains(text), "no {text:?} on the card:\n{screen}");
    }
    assert!(!card.contains("No model calls yet"), "{screen}");
    // Under the queue, after its todos.
    let queue = card.find("2 messages queued").expect("the queue");
    assert!(card.find("Model ").is_some_and(|at| at > queue), "{screen}");
}

#[test]
fn a_member_with_no_calls_and_no_workspace_says_so() {
    let mut app = app();
    let (screen, card) = hovering(&mut app, "REV1");
    for text in ["No model calls yet", "No repo or branch"] {
        assert!(card.contains(text), "no {text:?} on the card:\n{screen}");
    }
    for text in ["Tokens", "Cost", "Session", "Branch"] {
        assert!(!card.contains(text), "{text:?} on the card:\n{screen}");
    }
}

#[test]
fn a_session_with_no_price_or_start_leaves_them_out() {
    let mut app = app();
    app.process_command(for_agent(
        "m1",
        UiCommand::SetSessionTotals(SessionTotals {
            calls: 1,
            input_tokens: 950,
            unpriced_calls: 1,
            models: vec!["local/qwen3".into(), "openrouter/z-ai/glm-9".into()],
            ..SessionTotals::default()
        }),
    ));
    let (screen, card) = hovering(&mut app, "RUS433");
    for text in [
        "Models   local/qwen3, openrouter/z-ai/glm-9",
        "Tokens   950 in · 0 out",
        "Cost     Not priced",
    ] {
        assert!(card.contains(text), "no {text:?} on the card:\n{screen}");
    }
    assert!(!card.contains("Session"), "no start known:\n{screen}");
}
