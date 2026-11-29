use super::super::{plain_spans, role_spans, syntax_for_token, Role};
use super::*;
use crate::themes::Theme;

fn rust() -> &'static SyntaxReference {
    syntax_for_token("rust").expect("rust has a syntax")
}

/// `n` lines of Rust, its text `seed`'s own so that tests running at once
/// don't share blocks.
fn code(seed: &str, n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("let {seed}_{i} = \"{i}\"; /* {seed} */"))
        .collect()
}

#[test]
fn a_block_is_highlighted_once_and_kept_for_the_next_layout() {
    let lines = code("kept", 10);
    let first = roles(rust(), &lines).expect("highlighted");
    let again = roles(rust(), &lines).expect("kept");
    assert!(Arc::ptr_eq(&first, &again));
}

#[test]
fn roles_are_what_highlighting_line_by_line_gives() {
    let lines: Vec<String> = ["/* open", "   inside */", "fn x() { \"s\" }", ""]
        .into_iter()
        .map(String::from)
        .collect();
    let kept = roles(rust(), &lines).expect("highlighted");
    let mut highlighter = LineHighlighter::new(rust());
    let theme = Theme::cyber();
    for (line, roles) in lines.iter().zip(kept.iter()) {
        assert_eq!(
            role_spans(line, roles, &theme),
            highlighter.spans(line, &theme)
        );
    }
}

#[test]
fn short_code_is_highlighted_at_once_on_a_thread_that_highlights_later() {
    let _later = LaterHere::on();
    let lines = code("short", 3);
    let (kept, plain) = noting_plain(|| roles(rust(), &lines));
    assert!(kept.is_some());
    assert!(!plain);
}

#[test]
fn long_code_is_drawn_plain_until_another_thread_highlights_it() {
    let lines = code("long", 200);
    assert!(lines.iter().map(String::len).sum::<usize>() > LATER_BYTES);
    let later = LaterHere::on();
    let before = colored();
    let ((first, second), plain) = noting_plain(|| (roles(rust(), &lines), roles(rust(), &lines)));
    assert!(first.is_none() && second.is_none());
    assert!(plain);
    wait_for_colors();
    assert!(colored() > before);
    let (kept, plain) = noting_plain(|| roles(rust(), &lines));
    drop(later);
    assert!(!plain);
    let at_once = highlight(rust(), &lines);
    assert_eq!(kept.as_deref(), Some(&*at_once));
}

#[test]
fn a_thread_that_does_not_highlight_later_never_draws_plain() {
    let lines = code("sync", 200);
    {
        let _later = LaterHere::on();
        assert!(roles(rust(), &lines).is_none());
    }
    // Under way on another thread, it is highlighted here all the same.
    let (kept, plain) = noting_plain(|| roles(rust(), &lines));
    assert!(kept.is_some());
    assert!(!plain);
    wait_for_colors();
}

#[test]
fn past_the_limit_the_blocks_used_longest_ago_are_forgotten() {
    let mut store = Store::default();
    let keys: Vec<Key> = (0..4)
        .map(|i| Key::of(rust(), &code(&format!("forget{i}"), 10)))
        .collect();
    let each = keys[0].memory();
    assert!(keys.iter().all(|key| key.memory() == each));
    let limit = each * 7 / 2;
    let none: Arc<[Roles]> = Arc::from(Vec::new());
    for key in &keys[..3] {
        store.keep_within(*key, Arc::clone(&none), limit);
    }
    assert!(store.used(keys[0]).is_some());
    store.keep_within(keys[3], none, limit);
    let kept: Vec<bool> = keys
        .iter()
        .map(|key| store.kept.contains_key(key))
        .collect();
    assert_eq!(kept, [true, false, false, true]);
    assert_eq!(store.bytes, each * 2);
}

#[test]
fn roles_that_do_not_fit_the_line_draw_it_plain() {
    let theme = Theme::cyber();
    let roles = [(Role::Keyword, 3), (Role::Plain, 40)];
    assert_eq!(
        role_spans("let x = 1;", &roles, &theme),
        plain_spans("let x = 1;", &theme)
    );
    let short = [(Role::Keyword, 3)];
    assert_eq!(
        role_spans("let x = 1;", &short, &theme),
        plain_spans("let x = 1;", &theme)
    );
}
