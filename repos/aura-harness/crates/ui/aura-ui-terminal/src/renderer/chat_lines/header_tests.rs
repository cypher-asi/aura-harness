use super::*;
use crate::components::MessageRole;
use crate::events::ChannelPostAuthor;
use chrono::{DateTime, Duration as Span, FixedOffset, TimeZone};
use ratatui::style::Modifier;
use std::time::Duration;

/// The clock the tests read: 27 Nov 2024, 20:31:00, one hour east.
fn now() -> DateTime<FixedOffset> {
    FixedOffset::east_opt(3600)
        .and_then(|zone| zone.with_ymd_and_hms(2024, 11, 27, 20, 31, 0).single())
        .expect("a valid time")
}

/// `message` sent `secs` seconds before [`now`].
fn sent(message: Message, secs: i64) -> Message {
    message.with_timestamp((now() - Span::seconds(secs)).to_utc())
}

/// A cache heading the coordinator's replies with `CO1`, read at [`now`].
fn channel_cache() -> ChatLineCache {
    let mut cache = ChatLineCache::default();
    cache.set_sender(Some("CO1"));
    cache.set_clock(now());
    cache
}

fn lay_out(cache: &mut ChatLineCache, chat: &VecDeque<Message>, posts: &[ChannelPostView]) {
    lay_out_in(cache, (chat, posts), &Theme::cyber());
}

fn lay_out_in(
    cache: &mut ChatLineCache,
    shown: (&VecDeque<Message>, &[ChannelPostView]),
    theme: &Theme,
) {
    let open = HashMap::new();
    let groups = GroupState {
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    cache.update(shown, (60, Measure::GRID), theme, "*", &groups);
}

/// The first line of every block, as text.
fn first_lines(cache: &ChatLineCache) -> Vec<String> {
    cache
        .blocks()
        .map(|block| block.lines.iter().find(|line| line.width() > 0))
        .map(|line| line.map(ToString::to_string).unwrap_or_default())
        .collect()
}

fn read_step() -> Message {
    let call = Activity::tool("call-1", "read_file", "{\"path\":\"a.rs\"}");
    let mut step = Message::activity(call, false);
    step.update_activity(|activity| activity.finish("read"));
    step
}

#[test]
fn a_coordinator_reply_is_headed_with_its_sender_and_time() {
    let chat = VecDeque::from([
        sent(Message::new(MessageRole::User, "what is left?"), 300),
        sent(read_step(), 250),
        sent(Message::new(MessageRole::Assistant, "Two tasks."), 210),
    ]);
    let mut cache = channel_cache();
    lay_out(&mut cache, &chat, &[]);
    let firsts = first_lines(&cache);
    assert_eq!(firsts.len(), 3, "{firsts:?}");
    assert!(!firsts[0].starts_with('@'), "the user's: {firsts:?}");
    assert!(!firsts[1].starts_with('@'), "a step: {firsts:?}");
    let reply = cache.blocks().nth(2).expect("the reply");
    assert_eq!(reply.lines[0].to_string(), "@ CO1 · 3m ago");
    assert_eq!(reply.lines[1].to_string().trim(), "Two tasks.");
}

#[test]
fn every_header_is_all_in_the_secondary_text_color_and_not_bold() {
    let chat = VecDeque::from([sent(Message::new(MessageRole::Assistant, "Done."), 200)]);
    let at_ms = u64::try_from((now() - Span::seconds(130)).timestamp_millis());
    let posts = [ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "re".to_string(),
            code: Some("RE36".to_string()),
            name: "Reviewer".to_string(),
        },
        text: "looks good".to_string(),
        reply_to: Some(1),
        at_ms: at_ms.expect("after 1970"),
        ..ChannelPostView::default()
    }];
    // Matrix's secondary differs from its muted, so the right one is
    // checked, not one that happens to match.
    for theme in [Theme::cyber(), Theme::matrix()] {
        let mut cache = channel_cache();
        lay_out_in(&mut cache, (&chat, &posts), &theme);
        let headers: Vec<&Line<'static>> = cache
            .blocks()
            .map(|block| &block.lines[0])
            .filter(|line| line.to_string().starts_with("@ "))
            .collect();
        assert_eq!(headers.len(), 2, "the post's and the reply's");
        for span in headers.iter().flat_map(|line| &line.spans) {
            assert_eq!(
                span.style.fg,
                Some(theme.colors.secondary),
                "{:?} in {}",
                span.content,
                theme.name
            );
            assert!(
                !span.style.add_modifier.contains(Modifier::BOLD),
                "{:?} in {}",
                span.content,
                theme.name
            );
        }
    }
}

#[test]
fn outside_a_channel_a_reply_has_no_header() {
    let chat = VecDeque::from([sent(Message::new(MessageRole::Assistant, "Hi."), 30)]);
    let mut cache = ChatLineCache::default();
    cache.set_clock(now());
    lay_out(&mut cache, &chat, &[]);
    assert_eq!(first_lines(&cache), ["Hi."]);
}

#[test]
fn an_agents_post_is_headed_and_the_users_keeps_its_label() {
    let at_ms = |secs: i64| u64::try_from((now() - Span::seconds(secs)).timestamp_millis());
    let posts = [
        ChannelPostView {
            seq: 1,
            text: "please review".to_string(),
            at_ms: at_ms(400).expect("after 1970"),
            ..ChannelPostView::default()
        },
        ChannelPostView {
            seq: 2,
            author: ChannelPostAuthor::Agent {
                id: "re".to_string(),
                code: Some("RE36".to_string()),
                name: "Reviewer".to_string(),
            },
            text: "looks good".to_string(),
            reply_to: Some(1),
            at_ms: at_ms(130).expect("after 1970"),
            ..ChannelPostView::default()
        },
    ];
    let mut cache = channel_cache();
    lay_out(&mut cache, &VecDeque::new(), &posts);
    let firsts = first_lines(&cache);
    assert_eq!(firsts, ["You", "@ RE36 ↩ · 2m ago"]);
}

#[test]
fn the_time_moves_on_without_laying_the_reply_out_again() {
    let chat = VecDeque::from([sent(Message::new(MessageRole::Assistant, "Done."), 200)]);
    let mut cache = channel_cache();
    lay_out(&mut cache, &chat, &[]);
    assert_eq!(first_lines(&cache), ["@ CO1 · 3m ago"]);
    let _ = cache.take_notes();

    cache.set_clock(now() + Span::seconds(120));
    lay_out(&mut cache, &chat, &[]);
    assert_eq!(first_lines(&cache), ["@ CO1 · 5m ago"]);
    let notes = cache.take_notes();
    assert_eq!(notes.afresh, 0, "{notes:?}");
    assert_eq!(notes.lines, 0, "{notes:?}");
}

#[test]
fn a_headed_reply_streamed_reads_as_one_laid_out_at_once() {
    let text = "First part.\n\nSecond part with `code`.\n\n```rust\nfn f() {}\n```\n\nEnd.";
    let mut reply = sent(Message::new(MessageRole::Assistant, ""), 20);
    reply.set_streaming(true);
    let mut chat = VecDeque::from([reply]);
    let mut streamed = channel_cache();
    let chars: Vec<char> = text.chars().collect();
    for chunk in chars.chunks(4) {
        chat[0].append(&chunk.iter().collect::<String>());
        lay_out(&mut streamed, &chat, &[]);
    }
    let done = VecDeque::from([sent(Message::new(MessageRole::Assistant, text), 20)]);
    let mut fresh = channel_cache();
    lay_out(&mut fresh, &done, &[]);
    let lines = |cache: &ChatLineCache| cache.blocks().map(|b| b.lines.clone()).collect::<Vec<_>>();
    assert_eq!(lines(&streamed), lines(&fresh));
    assert_eq!(first_lines(&streamed), ["@ CO1 · 20s ago"]);
}

#[test]
fn only_a_header_on_screen_says_when_it_changes() {
    let chat = VecDeque::from([
        sent(Message::new(MessageRole::User, "status?"), 240),
        sent(Message::new(MessageRole::Assistant, "On track."), 210),
    ]);
    let mut cache = channel_cache();
    lay_out(&mut cache, &chat, &[]);
    let (reply_row, _) = cache
        .order
        .last()
        .and_then(|&key| cache.row_of(key, cache.block_gap()))
        .expect("the reply's rows");
    assert_eq!(cache.time_due(&(0..reply_row)), None, "the reply is below");
    // 3m 30s old: `3m ago` until it is 4 minutes old.
    assert_eq!(
        cache.time_due(&(0..reply_row + 1)),
        Some(Duration::from_secs(30))
    );
}
