//! Another agent's message given to the running turn
//! (`UiCommand::MailSteered`) folds to its headline with how it went,
//! `· added to the running turn`, and opens like any inbox message: a
//! click, the front end's `ChatAction::ToggleGroup` or `Ctrl+O` shows who
//! sent it, how it was delivered, when it arrived and its whole body. It
//! is the harness's line, so the turn around it goes on.

use super::*;
use crate::events::{MailDelivery, SteeredMail, ToolData, UiCommand};
use crate::view::chat::{ChatAction, Element};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const BODY: &str = "Harden phases 2 to 6 of the queue.";

/// The follow-up COO7 sent, as the agent gets it.
fn prompt() -> String {
    let head = crate::inbox::header(
        crate::inbox::InboxKind::Request,
        "7a",
        "COO7",
        "coordinator",
        "PQ hardening Phases 2-6",
    );
    format!("{head}\n\n{BODY}\nKeep the tests green.")
}

fn screen(app: &mut crate::App) -> String {
    render_rows_sized(app, 120, 80).join("\n")
}

fn run_tool(app: &mut crate::App, id: &str) {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: id.into(),
        name: "run_command".into(),
        args: format!(r#"{{"shell_script":"rg {id}"}}"#),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: id.into(),
        result: "found".into(),
        success: true,
    });
}

/// A turn of two steps, the follow-up, then two steps more.
fn turn_with_mail() -> crate::App {
    let mut app = crate::App::new();
    submit_message(&mut app, "harden the queue");
    run_tool(&mut app, "t1");
    run_tool(&mut app, "t2");
    app.process_command(UiCommand::MailSteered(SteeredMail {
        prompt: prompt(),
        delivery: MailDelivery::Injected,
    }));
    run_tool(&mut app, "t3");
    run_tool(&mut app, "t4");
    app
}

#[test]
fn it_folds_to_its_headline_with_how_it_went_and_a_click_opens_it_whole() {
    let mut app = turn_with_mail();
    let text = screen(&mut app);
    // The chat's column wraps it under its first word.
    assert!(
        text.contains("▸ COO7 wrote: PQ hardening Phases 2-6 ·"),
        "{text}"
    );
    assert!(text.contains("added to the running turn"), "{text}");
    assert!(!text.contains(BODY), "folded:\n{text}");

    click_label(&mut app, "PQ hardening");
    let text = screen(&mut app);
    assert!(text.contains("▾ COO7 wrote: PQ hardening"), "{text}");
    let at =
        (text.find("From COO7, coordinator ·")).unwrap_or_else(|| panic!("the facts:\n{text}"));
    assert!(text.contains("inject · arrived "), "{text}");
    let body = text
        .find(BODY)
        .unwrap_or_else(|| panic!("the body:\n{text}"));
    assert!(at < body, "the facts first:\n{text}");
    assert!(text.contains("Keep the tests green."), "{text}");
    assert!(!text.contains("(inbox"), "{text}");

    click_label(&mut app, "PQ hardening");
    assert!(!screen(&mut app).contains(BODY), "folded again");
}

#[test]
fn ctrl_o_opens_it_with_every_step_and_the_turn_goes_on_around_it() {
    let mut app = turn_with_mail();
    let started = app.turn_started_ms();
    app.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    let text = screen(&mut app);
    assert!(text.contains(BODY), "{text}");
    assert_eq!(app.turn_started_ms(), started, "no new turn");
    // The steps after it go on from the steps before.
    let numbered = |n: usize, id: &str| {
        text.lines()
            .any(|line| line.contains(&format!("{n} ▾  Ran rg {id}")))
    };
    assert!(numbered(2, "t2") && numbered(3, "t3"), "{text}");

    app.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    assert!(!screen(&mut app).contains(BODY), "folded with the rest");
}

#[test]
fn the_front_end_opens_it_and_gets_the_facts_before_the_body() {
    let mut app = turn_with_mail();
    app.set_host_chat(true);
    render_rows_sized(&mut app, 120, 40);
    let doc = &app.chat_view().expect("handed over").doc;
    let inbox = |block: &crate::view::chat::ChatBlock| {
        (block.elements.iter()).find_map(|element| match element {
            Element::Inbox { open, spans } => Some((*open, spans.clone())),
            _ => None,
        })
    };
    let block = (doc.blocks.iter())
        .find(|block| inbox(block).is_some())
        .expect("the follow-up's block");
    let Some((false, spans)) = inbox(block) else {
        panic!("folded: {:#?}", block.elements);
    };
    let headline: String = spans.iter().map(|span| span.text.as_str()).collect();
    assert!(
        headline.ends_with("PQ hardening Phases 2-6 · added to the running turn"),
        "{headline}"
    );
    let id = block.id;

    assert!(app.chat_action(ChatAction::ToggleGroup { block: id }));
    render_rows_sized(&mut app, 120, 40);
    let doc = &app.chat_view().expect("handed over").doc;
    let block = doc.blocks.iter().find(|block| block.id == id).unwrap();
    let paragraphs: Vec<String> = (block.elements.iter())
        .filter_map(|element| match element {
            Element::Paragraph(spans) => Some(spans.iter().map(|s| s.text.as_str()).collect()),
            _ => None,
        })
        .collect();
    assert!(
        paragraphs[0].starts_with("From COO7, coordinator · delivery: inject · arrived "),
        "{paragraphs:?}"
    );
    assert!(paragraphs.iter().any(|p| p == BODY), "{paragraphs:?}");
}
