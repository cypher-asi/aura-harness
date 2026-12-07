//! The last block of a channel member's card: the models its session
//! used, its tokens, its cost, how long its session has run, and its repo
//! and branch, what its cloud machine cost; what the card says while
//! those aren't known; and how it keeps up while it is open.

use super::member_card::{app, for_agent, hovering, zode};
use crate::events::{CallStats, SessionTotals, UiCommand};
use crate::host::{MachineCostView, PlacementState, PlacementView};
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

/// A session start 72 minutes back. Read once per test: the card treats
/// totals with another start as another session and redraws for them.
fn seventy_two_minutes_ago() -> u64 {
    aura_core_types::time::now_ms() - 72 * 60_000
}

/// `RUS433`'s session, started at `started_ms`, with what it used. The
/// start is passed in so the same totals sent twice are the same, even
/// when the clock ticks between them.
fn totals(started_ms: u64) -> UiCommand {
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
    app.process_command(totals(seventy_two_minutes_ago()));
    let (screen, card) = hovering(&mut app, "RUS433");
    for text in [
        "Model    claude-opus-4-1",
        "Tokens   12.4k in · 3.1k out",
        "Cache    1.2M read · 84.0k write",
        "Cost     est. $1.24",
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
        "Cost     1 call missing rate or usage",
    ] {
        assert!(card.contains(text), "no {text:?} on the card:\n{screen}");
    }
    assert!(!card.contains("Session"), "no start known:\n{screen}");
}

/// `RUS433` placed on a cloud machine that cost €0.42 so far.
fn on_a_machine(asleep: bool) -> UiCommand {
    UiCommand::SetPlacement {
        agent_id: "m1".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            asleep,
            machine_cost: Some(MachineCostView {
                total: "€0.4210".into(),
                per_hour: Some("€0.0510/h".into()),
            }),
            ..PlacementState::default()
        },
    }
}

#[test]
fn a_cloud_member_shows_what_its_machine_cost() {
    let mut app = app();
    app.process_command(totals(seventy_two_minutes_ago()));
    app.process_command(on_a_machine(false));
    let (screen, card) = hovering(&mut app, "RUS433");
    assert!(card.contains("Cost     est. $1.24"), "{screen}");
    assert!(card.contains("Machine  €0.4210 · €0.0510/h"), "{screen}");

    app.process_command(on_a_machine(true));
    let (screen, card) = hovering(&mut app, "RUS433");
    assert!(card.contains("Machine  €0.4210 · asleep"), "{screen}");
}

/// The card of a member off screen takes each new figure as it comes
/// and asks for a frame for it, and for nothing that changes nothing.
#[test]
fn an_open_card_updates_live_and_draws_only_for_a_change() {
    let started_ms = seventy_two_minutes_ago();
    let mut app = app();
    app.process_command(totals(started_ms));
    app.process_command(on_a_machine(false));
    hovering(&mut app, "RUS433");
    app.take_redraw();

    app.process_command(for_agent(
        "m1",
        UiCommand::CallStats(CallStats {
            model: "claude-opus-4-1".into(),
            input_tokens: 1_000,
            output_tokens: 900,
            cost_usd: Some(0.5),
            ..CallStats::default()
        }),
    ));
    assert!(
        app.take_redraw(),
        "a new figure on the open card draws a frame"
    );
    let (screen, card) = hovering(&mut app, "RUS433");
    assert!(card.contains("Tokens   13.4k in · 4.0k out"), "{screen}");
    assert!(card.contains("Cost     est. $1.74"), "{screen}");

    app.take_redraw();
    app.process_command(on_a_machine(false));
    assert!(!app.take_redraw(), "the same placement draws nothing");
    app.process_command(totals(started_ms));
    app.take_redraw();
    app.process_command(totals(started_ms));
    assert!(!app.take_redraw(), "the same totals draw nothing");
}
