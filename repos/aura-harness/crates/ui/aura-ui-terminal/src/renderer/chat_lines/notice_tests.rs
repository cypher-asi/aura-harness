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

fn warning(seq: u64) -> ChannelPostView {
    ChannelPostView {
        seq,
        at_ms: 1000,
        author: crate::events::ChannelPostAuthor::Agent { id: "abcd".into(), code: Some("RUS1055".into()), name: "Repair and resubmit #1175".into() },
        text: "Archived, but managed machine aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-13 couldn't be copied home: machine can't be reached (node seal failed: 404 Not Found); moving the agent anyway loses uncommitted work, unpushed commits and what it recorded after entry 289. Committed work that was pushed is safe. The cloud placement was retained for recovery. Check the machine and save its work before retrying.".into(),
        ..ChannelPostView::default()
    }
}

fn timed(role: MessageRole, line: &str) -> Message {
    Message::new(role, line).with_timestamp(chrono::DateTime::from_timestamp_millis(1000).unwrap())
}

#[test]
fn channel_notice_on_narrow_screen_is_one_warning_with_details_on_demand() {
    let posts = [warning(1)];
    let line = format!("Repair and resubmit #1175, archived: {}", posts[0].text);
    for (role, prefix) in [
        (MessageRole::System, ""),
        (MessageRole::User, HARNESS_LABEL),
    ] {
        let chat = VecDeque::from([timed(role, &format!("{prefix}{line}"))]);
        let mut cache = ChatLineCache::default();
        for expand_all in [false, true, false] {
            let groups = GroupState {
                plans: &HashMap::new(),
                records: None,
                open: &HashMap::new(),
                expand_all,
                turn_live: false,
            };
            cache.update(
                (&chat, &posts),
                (32, Measure::GRID),
                &Theme::cyber(),
                "*",
                &groups,
            );
            let blocks: Vec<_> = cache.blocks().collect();
            assert_eq!(blocks.len(), 1);
            let rows = &blocks[0].lines;
            let text = rows
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(text.contains("404"), expand_all, "{text}");
            if !expand_all {
                assert!(rows.iter().all(|row| row.width() <= 32));
                for word in ["Archived", "unpushed", "retrying", "Ctrl+O"] {
                    assert!(text.contains(word), "{text}");
                }
                assert!(!text.contains("aura-vm"));
            }
        }
        assert!(chat[0].content().contains("289"));
    }
}

#[test]
fn channel_notice_keeps_other_folded_events_and_ordinary_messages() {
    let posts = [warning(1), warning(2)];
    let echo = format!("Repair and resubmit #1175, archived: {}", posts[0].text);
    let folded = format!("{HARNESS_LABEL}{echo}\n\n{HARNESS_LABEL}Job completed.");
    let chat = [
        timed(MessageRole::User, &folded),
        timed(MessageRole::User, &echo),
        timed(MessageRole::System, &echo),
        timed(MessageRole::System, &echo),
    ];
    let mut view = ChannelView::new(chat.iter().collect(), &posts, false);
    let messages = view.messages();
    assert_eq!(messages.len(), 5);
    assert_eq!(messages.iter().filter(|m| m.content() == echo).count(), 2);
    assert!(messages
        .iter()
        .any(|m| m.content() == format!("{HARNESS_LABEL}Job completed.")));
}

fn burst_posts() -> Vec<ChannelPostView> {
    [("RUS1068",33,0),("RUS1052",17,269),("RUS1050",15,502)].into_iter().enumerate().map(|(i,(member,suffix,entry))| {
        let machine = format!("aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-{suffix}");
        ChannelPostView {
            seq:i as u64+1, at_ms:1000+100*i as u64,
            author:crate::events::ChannelPostAuthor::Agent {id: member.into(),code:Some(member.into()),name:member.into()},
            text:format!("Archived, but recovery of managed machine {machine} is incomplete: machine {machine} can't be reached (node {machine} seal failed: 404 Not Found; its node doesn't answer on the machine either); moving the agent anyway loses the uncommitted work on that machine since its last sleep (the changes saved then are kept), any commits it hasn't pushed, and what it recorded after entry {entry}, the last one copied here. Committed work that was pushed is safe. The cloud placement was retained for recovery. Temporary failures retry automatically. Sign in again if requested."),
            ..ChannelPostView::default()
        }
    }).collect()
}

fn narrow(cache: &mut ChatLineCache, posts: &[ChannelPostView], expand_all: bool) -> Vec<String> {
    let groups = GroupState {
        plans: &HashMap::new(),
        records: None,
        open: &HashMap::new(),
        expand_all,
        turn_live: false,
    };
    cache.update(
        (&VecDeque::new(), posts),
        (32, Measure::GRID),
        &Theme::cyber(),
        "*",
        &groups,
    );
    cache
        .blocks()
        .map(|block| {
            for line in &block.lines {
                assert!(line.width() <= 32, "width {}: {}", line.width(), line);
            }
            block
                .lines
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn archive_burst_grows_in_place_and_replays_with_every_diagnostic() {
    let posts = burst_posts();
    let mut cache = ChatLineCache::default();
    for count in 1..=3 {
        let rows = narrow(&mut cache, &posts[..count], false);
        assert_eq!(rows.len(), 1);
        for word in [
            "Archived",
            "incomplete",
            "unpushed",
            "retry",
            "Sign",
            "Ctrl+O",
        ] {
            assert!(rows[0].contains(word), "{rows:?}");
        }
        assert!(!rows[0].contains("aura-vm"));
        if count > 1 {
            assert!(rows[0].contains("RUS1052"));
        }
        assert_eq!(rows[0].contains("RUS1050"), count == 3);
    }
    let replay = narrow(&mut ChatLineCache::default(), &posts, false);
    let raw = narrow(&mut cache, &posts, true);
    assert_eq!(raw.len(), 3);
    for (row, post) in raw.iter().zip(&posts) {
        assert_eq!(
            row.split_once("Archived,")
                .unwrap()
                .1
                .split_whitespace()
                .collect::<String>(),
            post.text
                .strip_prefix("Archived,")
                .unwrap()
                .split_whitespace()
                .collect::<String>()
        );
    }
    assert_eq!(narrow(&mut cache, &posts, false), replay);
}

#[test]
fn archive_bursts_stop_at_messages_replies_other_outcomes_and_time_gaps() {
    let posts = burst_posts();
    let chat = timed(MessageRole::Assistant, "Keep this reply")
        .with_timestamp(chrono::DateTime::from_timestamp_millis(1050).unwrap());
    let mut view = ChannelView::new(vec![&chat], &posts, false);
    let shown = view.messages();
    assert_eq!(shown.len(), 3);
    assert_eq!(shown[1].content(), chat.content());
    assert_eq!(shown[2].author(), Some("Recovery"));
    for change in 0..5 {
        let mut posts = burst_posts();
        match change {
            0 => posts[1].author = crate::events::ChannelPostAuthor::User,
            1 => posts[1].reply_to = Some(1),
            2 => posts[1].text = warning(2).text,
            3 => posts[1].text = "Ordinary post".into(),
            _ => posts[1].at_ms += 70_000,
        }
        let mut view = ChannelView::new(Vec::new(), &posts, false);
        let shown = view.messages();
        assert_eq!(shown.len(), 3);
        if matches!(change, 0 | 1 | 3) {
            assert_eq!(shown[1].content(), posts[1].text);
        }
    }
}
