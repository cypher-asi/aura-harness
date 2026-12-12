//! What laying a chat with long code out costs, as the load harness's
//! slowest frames do it. Ignored: run them optimized with `--ignored
//! --nocapture`.

use super::*;
use crate::components::MessageRole;
use std::fmt::Write as _;
use std::time::Instant;

/// A reply with a block of `lines` lines of Rust, `seed`'s own, and a line
/// after it.
fn code_reply(seed: &str, lines: usize) -> String {
    let mut text = String::from("Here it is:\n\n```rust\n");
    for i in 0..lines {
        let _ = writeln!(text, "    let {seed}_{i} = \"{i}\"; /* {seed} */");
    }
    text.push_str("```\n\nThat's all.\n");
    text
}

/// Lay `chat` out `width` columns wide on a thread that highlights later,
/// printing how long it took and what it laid out.
fn timed(name: &str, cache: &mut ChatLineCache, chat: &VecDeque<Message>, width: usize) {
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: true,
    };
    syntax::highlight_later(true);
    let started = Instant::now();
    cache.update(
        (chat, &[]),
        (width, Measure::GRID),
        &Theme::cyber(),
        "*",
        &groups,
    );
    let took = started.elapsed().as_secs_f64() * 1000.0;
    syntax::highlight_later(false);
    let notes = cache.take_notes();
    println!(
        "{name}: {took:.2} ms; {} afresh, {} on, {} from the start; {} lines, {} plain",
        notes.afresh, notes.continued, notes.restarted, notes.lines, notes.plain_lines
    );
}

#[test]
#[ignore = "timings: run it optimized with --ignored --nocapture"]
fn the_costs_of_a_chat_with_long_code() {
    let mut chat = VecDeque::new();
    for turn in 0..4 {
        chat.push_back(Message::new(MessageRole::User, &format!("show me {turn}")));
        let reply = code_reply(&format!("timed{turn}"), 1000);
        chat.push_back(Message::new(MessageRole::Assistant, &reply));
    }
    let open = code_reply("open", 1000);
    let cut = open.rfind("```\n").expect("the closing fence");
    let mut reply = Message::new(MessageRole::Assistant, &open[..cut]);
    reply.set_streaming(true);
    chat.push_back(Message::new(MessageRole::User, "and one more"));
    chat.push_back(reply);

    // Shown before, so the closed blocks' highlighting is kept.
    timed("first shown", &mut ChatLineCache::default(), &chat, 120);
    syntax::wait_for_colors();
    let mut cache = ChatLineCache::default();
    timed("a switch back", &mut cache, &chat, 120);
    timed("the next frame", &mut cache, &chat, 120);
    syntax::wait_for_colors();
    timed("the frame its colors arrive in", &mut cache, &chat, 120);
    timed("a resize", &mut cache, &chat, 100);
    syntax::wait_for_colors();
    timed(
        "the frame after the resize's colors",
        &mut cache,
        &chat,
        100,
    );
}
