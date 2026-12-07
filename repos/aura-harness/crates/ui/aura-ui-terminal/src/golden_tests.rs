//! Cell goldens: a screen's cells as text, compared with the golden
//! recorded before a batch of the zui migration moved what drew them
//! (`repos/zui/docs/design.md`). A blank cell's foreground colour shows
//! nowhere, so it is left out of the comparison.
//!
//! Besides the goldens a test checks by name ([`check_in`]), screens
//! [`crate::render`] draws in a watched test module are checked
//! ([`witness`]): the first screen of a test, or its first with a menu or
//! a dialog open, named after the test, in the folder of the batch that
//! moved what it shows.
//!
//! The rule the witnessed goldens are trimmed by: **each watched test
//! module keeps one witnessed screen, its first test's by name.** One
//! screen a module pins what its tests draw through zui; the rest drew
//! the same parts in other states and grew the goldens past 10 MB. A
//! witnessed screen is checked only while its golden is kept, and
//! [`the_witnessed_goldens_keep_one_screen_per_module`] fails on any
//! other (`AURA_TRIM_GOLDENS=1` deletes them). Goldens checked by name
//! (`chrome`, `primitives`) are kept whole.
//!
//! A missing golden checked by name is written; `AURA_UPDATE_GOLDENS=1`
//! writes every golden again, the witnessed ones too, which the trim then
//! cuts back to one a module.

use ratatui::buffer::Buffer;
use std::cell::Cell;
use std::fmt::Write as _;

/// The test modules whose screens are witnessed, each with its folder.
const WATCHED: &[(&str, &str)] = &[
    ("renderer::run_log::", "side_views"),
    ("renderer::bench_panel::", "side_views"),
    ("renderer::benchmarks::", "side_views"),
    ("renderer::host_tab::", "side_views"),
    ("renderer::plan_doc::", "side_views"),
    ("renderer::repo_tab::", "side_views"),
    ("renderer::flow::", "side_views"),
    ("renderer::graph::", "side_views"),
    ("app::flow::tests::", "side_views"),
    ("app::workflow::", "side_views"),
    ("app::run_log::", "side_views"),
    ("canvas::", "side_views"),
    ("renderer::todo_drawer::", "lists"),
    ("renderer::queue_panel::", "lists"),
    ("renderer::list_drawer::", "lists"),
    ("renderer::detail::", "lists"),
    ("renderer::side_list::", "lists"),
    ("renderer::channel_queue::", "lists"),
    ("renderer::tests::list_primary", "lists"),
    ("renderer::tests::channel_queue", "lists"),
    ("renderer::tests::chat_floor", "lists"),
    ("renderer::tests::input_with_drawer", "lists"),
    ("renderer::tests::list_padding", "lists"),
    ("renderer::tests::list_rows", "lists"),
    ("renderer::tests::shell_lists", "lists"),
    ("renderer::tests::todo_drawer", "lists"),
    ("renderer::tests::todos", "lists"),
    ("app::list_bands::", "lists"),
    ("app::tests::channel_todo_drawer_agents::", "lists"),
    ("app::tests::channel_queue", "lists"),
    ("app::tests::wheel_lists::", "lists"),
    ("app::tests::right_panels::", "lists"),
    ("renderer::hud::", "popups"),
    ("renderer::swarm::", "popups"),
    ("renderer::context_indicator::", "popups"),
    ("renderer::tests::context_card", "popups"),
    ("renderer::tests::context_panel", "popups"),
    ("renderer::tests::footer_buttons", "popups"),
    ("renderer::tests::footer_model_button", "popups"),
    ("renderer::tests::member_card", "popups"),
    ("renderer::tests::notice_borders", "popups"),
    ("renderer::tests::notice_links", "popups"),
    ("renderer::tests::notifications", "popups"),
    ("renderer::tests::swarm_graph", "popups"),
    ("renderer::tests::swarm_input", "popups"),
    ("renderer::tests::swarm_tab", "popups"),
    ("app::tests::attached_files", "popups"),
    ("app::tests::notices", "popups"),
    ("app::tests::pasted_images", "popups"),
    ("renderer::chat_panel::", "chat"),
    ("renderer::input::", "chat"),
    ("renderer::channel_welcome::", "chat"),
    ("renderer::tests::chat_", "chat"),
    ("renderer::tests::channel_welcome", "chat"),
    ("renderer::tests::code_colors", "chat"),
    ("renderer::tests::copy_buttons", "chat"),
    ("renderer::tests::input_", "chat"),
    ("renderer::tests::live_tail_scroll", "chat"),
    ("renderer::tests::sender_links", "chat"),
    ("renderer::tests::text_layout", "chat"),
    ("renderer::tests::reply_footer", "chat"),
    ("renderer::tests::thinking_", "chat"),
    ("renderer::tests::turn_activity", "chat"),
    ("renderer::tests::lines_below_clear", "chat"),
    ("app::host_chat", "chat"),
    ("app::selection", "chat"),
    ("app::panel_input", "chat"),
    ("app::tests::chat_waiting", "chat"),
    ("app::tests::chat_scrollbar", "chat"),
    ("app::tests::input_", "chat"),
    ("app::tests::multi_line_input", "chat"),
    ("app::tests::activity_blocks", "chat"),
    ("app::tests::reply_interrupted", "chat"),
    ("app::tests::image_tokens", "chat"),
];

/// The test modules whose first screen with a menu or a dialog open is
/// witnessed, in the `menus` folder: what batch 8 moves.
const OVERLAID: &[&str] = &[
    "app::context_menu::",
    "app::power::",
    "app::images::viewer_tests",
    "app::workflow::menu_tests",
    "app::tests::modals",
    "app::tests::form_modal",
    "app::tests::model_selector",
    "app::tests::channel_menu",
    "app::tests::agent_menu",
    "app::tests::dock_row_menu",
    "app::tests::chat_text_menu",
    "app::tests::slash_commands",
    "app::tests::channel_form",
    "app::tests::channel_mentions",
    "app::tests::approvals_and_mentions",
    "app::tests::dialog_survives_updates",
    "renderer::modals::",
    "renderer::context_menu::",
    "renderer::tests::modals",
    "renderer::tests::member_card_modal",
    "renderer::tests::context_panel",
    "renderer::tests::input_overlays",
    "renderer::tests::footer_model_button",
];

/// Watched tests whose first screen hangs on a timer (a flash, a slide)
/// rather than the clock's face: drawn a moment later, it differs.
const TIMED: &[&str] =
    &["renderer::tests::copy_buttons::clicking_copy_log_copies_the_log_and_says_so"];

thread_local! {
    /// Whether this test's first screen was witnessed already.
    static WITNESSED: Cell<bool> = const { Cell::new(false) };
    /// Whether this test's first screen with a menu or dialog open was
    /// witnessed already.
    static OVERLAY_WITNESSED: Cell<bool> = const { Cell::new(false) };
    /// Whether the screen being drawn has a menu or a dialog open.
    static OVERLAY: Cell<bool> = const { Cell::new(false) };
}

/// Note that the screen being drawn has a menu or a dialog open.
pub(crate) fn note_overlay() {
    OVERLAY.set(true);
}

/// Check the first screen a watched test draws against its golden, and
/// the first with a menu or dialog open of an overlaid one.
pub(crate) fn witness(buf: &Buffer) {
    let overlaid = OVERLAY.replace(false);
    let thread = std::thread::current();
    let Some(test) = thread.name() else {
        return;
    };
    if overlaid
        && OVERLAID.iter().any(|module| test.starts_with(module))
        && !OVERLAY_WITNESSED.replace(true)
        && !shows_the_clock(&rows(buf))
    {
        check_kept("menus", &test.replace("::", "."), buf);
    }
    let Some((_, folder)) = WATCHED.iter().find(|(module, _)| test.starts_with(module)) else {
        return;
    };
    if WITNESSED.replace(true) || TIMED.contains(&test) {
        return;
    }
    let rows = rows(buf);
    if !shows_the_clock(&rows) {
        check_kept(folder, &test.replace("::", "."), buf);
    }
}

/// Every cell's symbol, row by row.
fn rows(buf: &Buffer) -> String {
    let area = buf.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        let row: String = (area.left()..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect();
        let _ = writeln!(out, "{row}");
    }
    out
}

/// Whether `text` shows the time of day (`1:33 AM`) or a time since a
/// fixed past moment (`499033h 48m`): what the clock changes, which no
/// golden can hold.
fn shows_the_clock(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(5).any(|w| {
        w[0] == ':'
            && w[1].is_ascii_digit()
            && w[2].is_ascii_digit()
            && w[3] == ' '
            && matches!(w[4], 'A' | 'P')
    }) || chars
        .windows(6)
        .any(|w| w[..5].iter().all(char::is_ascii_digit) && w[5] == 'h')
}

/// Every cell's symbol, row by row, then each run of cells with a look
/// other than the default's: its row, columns and look.
fn dump(buf: &Buffer) -> String {
    let area = buf.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        let row: String = (area.left()..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect();
        let _ = writeln!(out, "{row}");
    }
    out.push_str("--\n");
    for y in area.top()..area.bottom() {
        let mut x = area.left();
        while x < area.right() {
            let look = look(buf, x, y);
            let start = x;
            while x < area.right() && self::look(buf, x, y) == look {
                x += 1;
            }
            if look != self::look(&Buffer::empty(ratatui::layout::Rect::new(0, 0, 1, 1)), 0, 0) {
                let _ = writeln!(out, "{y} {start}..{x} {look}");
            }
        }
    }
    out
}

fn look(buf: &Buffer, x: u16, y: u16) -> String {
    let cell = &buf[(x, y)];
    format!(
        "{:?} {:?} {:?} {:?}",
        cell.fg, cell.bg, cell.modifier, cell.underline_color
    )
}

/// The folders of witnessed goldens, which the trim rule cuts.
const WITNESSED_FOLDERS: &[&str] = &["side_views", "lists", "popups", "chat", "menus"];

/// The goldens' folder `folder`.
fn golden_dir(folder: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/app/tests/golden")
        .join(folder)
}

/// [`check_in`] for a witnessed screen: only while its golden is kept,
/// or when goldens are being recorded again.
fn check_kept(folder: &str, name: &str, buf: &Buffer) {
    let kept = golden_dir(folder).join(format!("{name}.txt")).exists();
    if kept || std::env::var_os("AURA_UPDATE_GOLDENS").is_some() {
        check_in(folder, name, buf);
    }
}

/// Compare `buf` with the golden `name` of `folder`, writing it when it
/// is missing or goldens are being recorded again.
pub(crate) fn check_in(folder: &str, name: &str, buf: &Buffer) {
    let dir = golden_dir(folder);
    let path = dir.join(format!("{name}.txt"));
    let got = dump(buf);
    let update = std::env::var_os("AURA_UPDATE_GOLDENS").is_some();
    if update || !path.exists() {
        std::fs::create_dir_all(&dir).expect("the goldens' folder");
        std::fs::write(&path, &got).expect("the golden written");
        return;
    }
    let want = shown(&std::fs::read_to_string(&path).expect("the golden read"));
    let got = shown(&got);
    if want != got {
        let root = "/workspace/repos/aura-harness/crates/ui/aura-ui-terminal/src/app/tests/golden";
        let recorded = std::path::Path::new(root)
            .join(folder)
            .join(format!("{name}.txt"));
        std::fs::write(recorded, dump(buf)).expect("record the changed golden");
        let first = want
            .lines()
            .zip(got.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        panic!(
            "{name} differs from its golden from line {first}:\nwant: {}\n got: {}",
            want.lines().nth(first).unwrap_or_default(),
            got.lines().nth(first).unwrap_or_default()
        );
    }
}

/// `dump` with the foreground colour of its blank cells left out, each
/// cell's look on a line of its own.
fn shown(dump: &str) -> String {
    let (rows, runs) = dump.split_once("--\n").unwrap_or((dump, ""));
    let rows: Vec<Vec<char>> = rows.lines().map(|row| row.chars().collect()).collect();
    let mut out = rows
        .iter()
        .map(|row| row.iter().collect::<String>() + "\n")
        .collect::<String>();
    for run in runs.lines() {
        let mut parts = run.splitn(3, ' ');
        let (Some(y), Some(span), Some(look)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let y: usize = y.parse().unwrap_or_default();
        let (from, to) = span.split_once("..").unwrap_or_default();
        let (from, to): (usize, usize) = (from.parse().unwrap_or(0), to.parse().unwrap_or(0));
        for x in from..to {
            let blank = rows.get(y).and_then(|row| row.get(x)) == Some(&' ');
            let rest = match look.strip_prefix("Rgb(") {
                Some(rgb) => rgb.split_once(") ").map(|(_, rest)| rest),
                None => look.split_once(' ').map(|(_, rest)| rest),
            };
            let look = match rest {
                Some(rest) if blank => format!("_ {rest}"),
                _ => look.to_string(),
            };
            if look != "_ Reset NONE Reset" {
                let _ = writeln!(out, "{y} {x} {look}");
            }
        }
    }
    out
}

/// The test module a witnessed golden's file name `name` belongs to: its
/// test's path without the test's own name.
fn module_of(name: &str) -> &str {
    let name = name.strip_suffix(".txt").unwrap_or(name);
    name.rsplit_once('.').map_or(name, |(module, _)| module)
}

/// The witnessed goldens of `folder` past the first of each module, by
/// name: those the trim rule cuts.
fn extra_goldens(folder: &str) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(golden_dir(folder)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".txt"))
        .collect();
    names.sort();
    let mut seen = std::collections::BTreeSet::new();
    names
        .iter()
        .filter(|name| !seen.insert(module_of(name).to_string()))
        .map(|name| golden_dir(folder).join(name))
        .collect()
}

#[test]
fn the_witnessed_goldens_keep_one_screen_per_module() {
    let extra: Vec<std::path::PathBuf> = WITNESSED_FOLDERS
        .iter()
        .flat_map(|folder| extra_goldens(folder))
        .collect();
    if std::env::var_os("AURA_TRIM_GOLDENS").is_some() {
        for path in &extra {
            std::fs::remove_file(path).expect("an extra golden deleted");
        }
        return;
    }
    assert!(
        extra.is_empty(),
        "each watched module keeps one witnessed golden, its first test's by name; \
         run with AURA_TRIM_GOLDENS=1 to delete these: {extra:#?}"
    );
}

#[test]
fn a_golden_belongs_to_its_tests_module() {
    assert_eq!(
        module_of("renderer.tests.chat_view.a_reply_wraps.txt"),
        "renderer.tests.chat_view"
    );
}
