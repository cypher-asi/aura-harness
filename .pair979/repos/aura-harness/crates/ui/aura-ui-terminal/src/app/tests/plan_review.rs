//! Plans waiting for review in a channel's chat (`/plan <request>`): the
//! review bar, its buttons, editing a plan in the input, a typed go, and
//! a bare `/plan`'s hint. Plain messages still go out as they did.

use super::channel_member_chat::app_in_channel_with_events;
use super::*;
use crate::app::ReviewAction;
use crate::events::{ChannelCommand, PlanDecision, PlanReviewAnswer, PlanReviewView};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

const PLAN: &str = "---\nname: Login form\noverview: A login form.\ntodos:\n- id: form\n  content: Add the form\n  status: pending\n---\n\n# Login form\n\n<!-- end of generated header: edit below -->\n\n## The change\n\nOn the home page.\n";

fn review(member: &str, code: &str, at_ms: u64) -> PlanReviewView {
    PlanReviewView {
        member: member.to_string(),
        code: code.to_string(),
        subject: "Login".to_string(),
        path: ".aura/plans/login.plan.md".to_string(),
        name: "Login form".to_string(),
        text: PLAN.to_string(),
        revising: false,
        at_ms,
    }
}

fn set_reviews(app: &mut App, reviews: Vec<PlanReviewView>) {
    app.process_command(UiCommand::Channel(ChannelCommand::PlanReviews {
        channel_id: "c1".to_string(),
        reviews,
    }));
}

/// The coordinator's chat of `#zode` on screen with RE36's plan waiting.
fn waiting() -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, rx) = app_in_channel_with_events("co");
    set_reviews(&mut app, vec![review("re", "RE36", 1)]);
    (dir, app, rx)
}

fn answers(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<PlanReviewAnswer> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::ReviewPlan(answer) => Some(answer),
            _ => None,
        })
        .collect()
}

fn proceeded(edited: Option<&str>) -> PlanReviewAnswer {
    PlanReviewAnswer {
        coordinator: "co".to_string(),
        member: "re".to_string(),
        decision: PlanDecision::Proceed {
            edited: edited.map(str::to_string),
        },
    }
}

#[test]
fn reviews_show_only_in_their_channels_coordinator_chat() {
    let (_dir, mut app, _rx) = waiting();
    assert_eq!(app.chat_plan_reviews().len(), 1);
    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    assert!(app.chat_plan_reviews().is_empty(), "a member's chat");
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    set_reviews(
        &mut app,
        vec![review("re", "RE36", 1), review("sb", "SUB2", 2)],
    );
    assert_eq!(app.chat_plan_reviews()[0].code, "SUB2", "newest first");
    set_reviews(&mut app, Vec::new());
    assert!(app.chat_plan_reviews().is_empty());
}

#[test]
fn proceed_sends_the_plan_as_written_and_cancel_asks_first() {
    let (_dir, mut app, mut rx) = waiting();
    app.review_action("re", ReviewAction::Proceed);
    assert_eq!(answers(&mut rx), [proceeded(None)]);

    app.review_action("re", ReviewAction::Cancel);
    assert!(answers(&mut rx).is_empty(), "armed only");
    assert_eq!(app.armed_review_cancel(), Some("re"));
    app.review_action("re", ReviewAction::Open);
    assert_eq!(app.armed_review_cancel(), None, "another button disarms it");
    assert!(matches!(app.detail_view(), Some(DetailView::Plan(_))));
    app.review_action("re", ReviewAction::Cancel);
    app.review_action("re", ReviewAction::Cancel);
    let [answer] = answers(&mut rx).try_into().unwrap();
    assert_eq!(answer.decision, PlanDecision::Cancel);
}

#[test]
fn a_plan_being_revised_only_opens() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    let revising = PlanReviewView {
        revising: true,
        ..review("re", "RE36", 1)
    };
    set_reviews(&mut app, vec![revising]);
    for action in [
        ReviewAction::Proceed,
        ReviewAction::Edit,
        ReviewAction::Cancel,
    ] {
        app.review_action("re", action);
    }
    assert!(answers(&mut rx).is_empty());
    assert!(app.input().is_empty(), "no edit");
}

#[test]
fn editing_a_plan_proceeds_with_the_edits_on_enter_and_esc_stops() {
    let (_dir, mut app, mut rx) = waiting();
    type_keys(&mut app, "draft");
    app.review_action("re", ReviewAction::Edit);
    assert!(app
        .input()
        .starts_with("# Login form\n\nA login form.\n\n## Todos\n\n- Add the form\n"));
    assert!(app.input().contains("## The change"), "{}", app.input());
    assert_eq!(app.review_edit_code(), Some("RE36"));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.input(), "draft", "the draft is back");
    assert!(answers(&mut rx).is_empty());

    // Unchanged, Enter proceeds as written.
    app.review_action("re", ReviewAction::Edit);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(answers(&mut rx), [proceeded(None)]);
    assert_eq!(app.input(), "draft");

    app.review_action("re", ReviewAction::Edit);
    type_keys(&mut app, "More.");
    app.handle_key(key(KeyCode::Enter));
    let [answer] = answers(&mut rx).try_into().unwrap();
    let PlanDecision::Proceed {
        edited: Some(edited),
    } = answer.decision
    else {
        panic!("edits sent: {answer:?}");
    };
    assert!(edited.ends_with("On the home page.More."), "{edited}");
    assert_eq!(app.review_edit_code(), None);
}

#[test]
fn a_typed_go_proceeds_with_the_one_plan_waiting_or_asks_which() {
    let (_dir, mut app, mut rx) = waiting();
    submit(&mut app, "Proceed.");
    assert_eq!(answers(&mut rx), [proceeded(None)]);

    set_reviews(
        &mut app,
        vec![review("re", "RE36", 1), review("sb", "SUB2", 2)],
    );
    submit(&mut app, "go ahead");
    assert!(answers(&mut rx).is_empty(), "two wait: which?");
    submit(&mut app, "/build re36");
    assert_eq!(answers(&mut rx), [proceeded(None)]);
}

#[test]
fn plain_messages_still_go_to_the_coordinator() {
    let (_dir, mut app, mut rx) = waiting();
    submit(&mut app, "Proceed with the header too");
    let sent: Vec<UiEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(
        sent.iter().any(|event| matches!(event,
            UiEvent::UserMessage { agent_id, text, .. }
                if agent_id == "co" && text == "Proceed with the header too")),
        "{sent:?}"
    );
    assert!(!sent
        .iter()
        .any(|event| matches!(event, UiEvent::ReviewPlan(_))));
}

#[test]
fn a_bare_plan_in_a_channel_hints_at_what_it_does() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    submit(&mut app, "/plan");
    assert_eq!(app.input(), "/plan ");
    assert!(rx.try_recv().is_err(), "nothing sent");
    type_keys(&mut app, "a login form");
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::PlanInChannel { text, .. }) if text == "a login form"
    ));
}

#[test]
fn the_bar_draws_the_plan_and_its_buttons_answer_clicks() {
    let (_dir, mut app, mut rx) = waiting();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    draw(&mut app, &mut terminal);
    let buffer = terminal.backend().buffer().clone();
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect();
    let heading = rows
        .iter()
        .position(|row| row.contains("Plan for review · RE36 · Login form — proceed?"))
        .unwrap_or_else(|| panic!("no review row:\n{}", rows.join("\n")));
    let buttons = &rows[heading + 1];
    for label in ["Open plan", "Edit", "Proceed", "Cancel"] {
        assert!(buttons.contains(label), "{buttons}");
    }
    let column = buttons[..buttons.find("Proceed").unwrap()].chars().count();
    let row = u16::try_from(heading + 1).unwrap();
    crate::app::tests_support::click(&mut app, u16::try_from(column).unwrap() + 1, row);
    assert_eq!(answers(&mut rx), [proceeded(None)]);
}
