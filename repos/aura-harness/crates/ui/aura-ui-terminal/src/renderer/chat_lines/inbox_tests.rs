use super::*;
use crate::design::is_terminal_text;
use crate::events::MailDelivery;
use crate::inbox::{header, InboxKind};
use crate::renderer::text::display_width;

const SUBJECT: &str = "Check the Vercel deploy after the website moved to apps/web \
                       and the old Next config was dropped";

/// A reply from ENG19 about [`SUBJECT`], with a body and a report line.
fn reply() -> Message {
    let header = header(InboxKind::Reply, "9", "ENG19", "engineer", SUBJECT);
    let text = format!(
        "{header}\n\nThe deploy is green.\n\n<task_report todo_id=\"t1\" ok=\"true\" pushed=\"\"/>"
    );
    Message::new(MessageRole::User, &text)
}

fn drawn(message: &Message, width: usize) -> (Vec<String>, Laid, Vec<ToggleRow>) {
    let parts = inbox_parts(message).expect("an inbox message");
    let (laid, toggles) = inbox_lines(message, &parts, (width, Measure::GRID), &Theme::default());
    let rows = laid.lines.iter().map(ToString::to_string).collect();
    (rows, laid, toggles)
}

#[test]
fn a_long_reply_wraps_under_its_first_word_and_every_row_opens_it() {
    let (rows, _, toggles) = drawn(&reply(), 40);
    assert!(rows.len() > 2, "{rows:#?}");
    assert!(rows[0].starts_with("▸ ENG19 replied: Check"), "{rows:#?}");
    for row in &rows[1..] {
        assert!(row.starts_with("  ") && !row.starts_with("   "), "{row:?}");
    }
    assert!(rows.iter().all(|row| display_width(row) <= 40), "{rows:#?}");
    assert!(!rows.concat().contains('…'), "never cut short: {rows:#?}");
    let words: Vec<&str> = rows.iter().flat_map(|row| row.split_whitespace()).collect();
    assert_eq!(words.join(" "), format!("▸ ENG19 replied: {SUBJECT}"));
    let lines: Vec<usize> = toggles.iter().map(|toggle| toggle.line).collect();
    assert_eq!(lines, (0..rows.len()).collect::<Vec<_>>());
    assert!(toggles.iter().all(|toggle| !toggle.open));
}

#[test]
fn the_code_is_terminal_text_the_verb_muted_and_the_subject_text() {
    let theme = Theme::default();
    let message = reply();
    let spans = headline(&inbox_parts(&message).unwrap(), &theme);
    let [code, verb, subject] = spans.as_slice() else {
        panic!("three spans: {spans:?}");
    };
    assert_eq!(code.content, "ENG19");
    assert!(is_terminal_text(code.style));
    assert_eq!(code.style.fg, Some(theme.colors.secondary));
    assert_eq!(verb.content, " replied: ");
    assert_eq!(verb.style.fg, Some(theme.colors.muted));
    assert_eq!(subject.content, SUBJECT);
    assert_eq!(subject.style.fg, Some(theme.colors.text));
}

#[test]
fn open_it_shows_its_body_as_the_agents_text_without_the_model_lines() {
    let mut message = reply();
    message.set_expanded(true);
    let (rows, laid, toggles) = drawn(&message, 80);
    assert!(rows[0].starts_with("▾ ENG19 replied:"), "{rows:#?}");
    assert!(toggles.iter().all(|toggle| toggle.open));
    let body = rows
        .iter()
        .position(|row| row.contains("The deploy is green."))
        .expect("the body");
    assert!(toggles.iter().all(|toggle| toggle.line < body));
    assert!(matches!(laid.prose.get(body), Some(Some(_))), "prose");
    let all = rows.join("\n");
    assert!(!all.contains("(inbox"), "{all}");
    assert!(!all.contains("task_report"), "{all}");
}

#[test]
fn a_first_line_that_names_no_sender_is_the_headline_whole() {
    let message = Message::new(
        MessageRole::User,
        "Something else\n(inbox message 4 from RE36, Reviewer)\nHi.",
    );
    let (rows, _, _) = drawn(&message, 60);
    assert_eq!(rows, ["▸ Something else"]);
}

#[test]
fn the_facts_say_who_sent_it_how_and_when() {
    let facts = delivery_facts(
        Some("COO7, coordinator"),
        MailDelivery::Injected,
        "14:02:33",
    );
    assert_eq!(
        facts,
        "From COO7, coordinator · delivery: inject · arrived 14:02:33"
    );
    let facts = delivery_facts(None, MailDelivery::Interrupted, "09:00:00");
    assert_eq!(
        facts,
        "From an agent · delivery: interrupt · arrived 09:00:00"
    );
}

#[test]
fn mail_given_to_a_running_turn_says_how_it_went_and_open_its_facts() {
    let header = header(InboxKind::Request, "7", "COO7", "coordinator", "Harden");
    let mut mail = Message::mail(&format!("{header}\n\nDo it."), MailDelivery::Waiting);
    let (rows, _, _) = drawn(&mail, 200);
    assert_eq!(
        rows,
        ["▸ COO7 wrote: Harden · its turn couldn't take it now, so it waits for the turn to end"]
    );
    mail.set_expanded(true);
    let (rows, _, _) = drawn(&mail, 200);
    assert!(
        rows[1].starts_with("From COO7, coordinator · delivery: inject · arrived "),
        "{rows:#?}"
    );
    assert!(rows.iter().any(|row| row.contains("Do it.")), "{rows:#?}");
}
