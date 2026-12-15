//! A notice the harness gave the agent, which started a turn, drawn as
//! the harness's quiet lines: one per thing it reports, never its machine
//! tags or the instructions meant for the agent.

use super::*;
use crate::components::MessageRole;
use aura_ui::inbox::HARNESS_LABEL;
use aura_ui::notice::QUEUE_CHANGES;

const SHA: &str = "aa836039aa836039aa836039aa836039aa836039";
const LANDED: &str = "q801 landed: #411 rust-engineer #257 aura/hamburger-rus257 (merge aa836039)";
const FAILED: &str = "q802 failed: #412 rust-engineer #258 aura/footer-rus258: test `links` failed";
const PARKED: &str = "q803 parked: rust-engineer #259 aura/tabs-rus259: main is broken";
const CLOSING: &str = "Update your status from these if you track it; call queue_status for \
                       the whole queue. Nothing here needs an answer.";

/// The merge queue notice of `changes`, as the coordinator is given it.
fn queue_notice(changes: &[&str]) -> String {
    let mut text = format!("{HARNESS_LABEL}{QUEUE_CHANGES}\n");
    for change in changes {
        text.push_str(&format!("- {change}\n"));
        if change.contains(" landed: ") {
            text.push_str(&format!(
                "<queue_landed branch=\"aura/hamburger-rus257\" merge=\"{SHA}\"/>\n"
            ));
        }
    }
    text.push('\n');
    text.push_str(CLOSING);
    text
}

/// Each block of `chat` as drawn: whether it is framed as the user's,
/// and its rows as text.
fn drawn(chat: &VecDeque<Message>) -> Vec<(bool, Vec<String>)> {
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut cache = ChatLineCache::default();
    cache.update(
        (chat, &[]),
        (160, Measure::GRID),
        &Theme::cyber(),
        "*",
        &groups,
    );
    cache
        .blocks()
        .map(|block| {
            let lines = block.lines.iter().map(ToString::to_string).collect();
            (block.user, lines)
        })
        .collect()
}

/// The one block of `text`, sent as the prompt of a turn.
fn notice_block(text: &str) -> (bool, Vec<String>) {
    let chat = VecDeque::from([Message::new(MessageRole::User, text)]);
    drawn(&chat).into_iter().next().unwrap_or_default()
}

fn assert_quiet(rows: &[String]) {
    let all = rows.join("\n");
    for hidden in [
        "Harness notice",
        QUEUE_CHANGES,
        "queue_landed",
        SHA,
        CLOSING,
    ] {
        assert!(!all.contains(hidden), "{hidden} drawn in:\n{all}");
    }
}

#[test]
fn a_landed_entry_is_one_quiet_line() {
    let (user, rows) = notice_block(&queue_notice(&[LANDED]));
    assert!(!user, "not framed as the user's message");
    assert_eq!(rows, [format!("Merge queue  {LANDED}")]);
    assert_quiet(&rows);
}

#[test]
fn a_failed_entry_says_why() {
    let (user, rows) = notice_block(&queue_notice(&[FAILED]));
    assert!(!user);
    assert_eq!(rows, [format!("Merge queue  {FAILED}")]);
    assert_quiet(&rows);
}

#[test]
fn a_notice_of_several_changes_is_a_line_each() {
    let (_, rows) = notice_block(&queue_notice(&[LANDED, FAILED, PARKED]));
    assert_eq!(
        rows,
        [LANDED, FAILED, PARKED].map(|change| format!("Merge queue  {change}"))
    );
    assert_quiet(&rows);
}

#[test]
fn another_notice_shows_what_happened_but_not_what_the_agent_is_told_to_do() {
    let text = format!(
        "{HARNESS_LABEL}The merge queue could not merge your push of `aura/x` into main: \
         tests failed\n\nOutput:\n```text\nerror[E0308]\n```\n\nFix it on this same branch."
    );
    let (user, rows) = notice_block(&text);
    assert!(!user);
    assert_eq!(
        rows,
        ["The merge queue could not merge your push of `aura/x` into main: tests failed"]
    );
}

#[test]
fn the_users_own_message_is_drawn_as_it_was() {
    let chat = VecDeque::from([Message::new(MessageRole::User, "Fix the footer")]);
    let blocks = drawn(&chat);
    assert!(blocks[0].0, "framed as the user's");
    assert!(
        blocks[0].1.iter().any(|row| row.contains("Fix the footer")),
        "{blocks:?}"
    );
}

#[test]
fn a_local_git_notice_leads_with_its_label_and_sets_its_facts_apart() {
    let text = "Local git: main fast-forwarded to 35407dd5 (2 commits from origin) in /repo.";
    let chat = VecDeque::from([Message::new(MessageRole::System, text)]);
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let theme = Theme::cyber();
    let mut cache = ChatLineCache::default();
    cache.update((&chat, &[]), (160, Measure::GRID), &theme, "*", &groups);
    let block = cache.blocks().next().expect("the notice's block");
    let row = block.lines.first().expect("its row");
    assert_eq!(
        row.to_string(),
        "Local git  main fast-forwarded to 35407dd5 (2 commits from origin) in /repo."
    );
    let style_of = |text: &str| {
        (row.spans.iter())
            .find(|span| span.content == text)
            .map_or_else(
                || panic!("{text:?} is no span of {row:?}"),
                |span| span.style,
            )
    };
    assert_eq!(style_of("Local git").fg, Some(theme.colors.secondary));
    for fact in ["35407dd5", "/repo"] {
        assert!(crate::design::is_terminal_text(style_of(fact)), "{fact}");
    }
    assert_eq!(
        style_of(" (2 commits from origin) in ").fg,
        Some(theme.colors.muted)
    );
}
