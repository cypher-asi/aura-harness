use super::*;

fn reply(text: &str) -> ReplyTo {
    ReplyTo::new("RUS561", Some("2026-12-06 14:03 UTC".to_string()), text)
}

#[test]
fn wrap_writes_the_head_the_quote_and_the_body() {
    let sent = reply("Shipping now.\n\nSecond paragraph.").wrap("Thanks!");
    assert_eq!(
        sent,
        "> Replying to RUS561 (2026-12-06 14:03 UTC):\n\
         > Shipping now.\n\
         >\n\
         > Second paragraph.\n\
         \n\
         Thanks!"
    );
}

#[test]
fn split_reads_back_what_wrap_wrote() {
    let cases: &[(Option<&str>, &str, &str)] = &[
        (Some("2026-12-06 14:03 UTC"), "one line", "body"),
        (None, "line one\n\nline three", "multi\nline body"),
        (Some("t"), "> a quote of a quote", ""),
        (None, "```\ncode\n```", "@RUS1 look"),
    ];
    for (at, quoted, body_text) in cases {
        let to = ReplyTo::new("Jane Doe", at.map(str::to_string), quoted);
        let sent = to.wrap(body_text);
        let replied = split(&sent).unwrap_or_else(|| panic!("{sent:?} reads as a reply"));
        assert_eq!(replied.author, "Jane Doe");
        assert_eq!(replied.at, *at);
        assert_eq!(replied.quote.join("\n"), to.quote, "{sent:?}");
        assert_eq!(replied.body, *body_text);
        assert_eq!(body(&sent), *body_text);
    }
}

#[test]
fn a_head_without_a_time_reads_replying_to_its_author() {
    let sent = ReplyTo::new("You", None, "hi").wrap("yo");
    assert_eq!(sent, "> Replying to You:\n> hi\n\nyo");
}

#[test]
fn a_long_quote_is_cut_at_its_lines() {
    let text: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
    let to = reply(&text.join("\n"));
    let lines: Vec<&str> = to.quote.lines().collect();
    assert_eq!(lines.len(), MOST_LINES);
    assert_eq!(lines.last(), Some(&"line 12…"));
}

#[test]
fn a_long_quote_is_cut_at_a_word_within_its_characters() {
    let text = "word ".repeat(200);
    let to = reply(&text);
    assert!(to.quote.chars().count() <= MOST_CHARS + 1, "{}", to.quote);
    assert!(to.quote.ends_with("word…"), "{}", to.quote);
}

#[test]
fn a_word_longer_than_the_room_is_cut_inside_it() {
    let text = "é".repeat(MOST_CHARS + 50);
    let to = reply(&text);
    assert_eq!(to.quote.chars().count(), MOST_CHARS + 1);
    assert!(to.quote.ends_with('…'));
}

#[test]
fn a_fence_the_cut_leaves_open_is_closed() {
    let mut text = String::from("Look:\n```rust\n");
    for n in 0..20 {
        text.push_str(&format!("let x{n} = {n};\n"));
    }
    text.push_str("```");
    let to = reply(&text);
    assert!(to.quote.ends_with("\n```"), "{}", to.quote);
    let fences = to.quote.lines().filter(|l| l.starts_with("```")).count();
    assert_eq!(fences, 2);
}

#[test]
fn a_reply_to_a_reply_quotes_only_its_words() {
    let first = reply("the original").wrap("my answer");
    let second = ReplyTo::new("You", None, &first);
    assert_eq!(second.quote, "my answer");
    assert_eq!(second.excerpt(), "my answer");
}

#[test]
fn text_that_is_no_reply_is_its_own_body() {
    let cases = [
        "plain text",
        "> a quote the user wrote\n\nand words",
        "> Replying to nobody\n> without a colon\n\nbody",
        "> Replying to X:\nno blank line before the body",
        "> Replying to :\n> empty author\n\nbody",
        "",
    ];
    for text in cases {
        assert_eq!(split(text), None, "{text:?}");
        assert_eq!(body(text), text);
    }
}

#[test]
fn the_excerpt_is_the_first_line_with_words() {
    let to = reply("\n\n   \n  first words  \nsecond");
    assert_eq!(to.excerpt(), "first words");
    let sent = to.wrap("b");
    assert_eq!(
        split(&sent).map(|r| r.excerpt().to_string()).as_deref(),
        Some("first words")
    );
}

#[test]
fn an_author_on_several_lines_is_put_on_one() {
    let to = ReplyTo::new("Jane\nDoe", None, "x");
    assert_eq!(to.author, "Jane Doe");
}
