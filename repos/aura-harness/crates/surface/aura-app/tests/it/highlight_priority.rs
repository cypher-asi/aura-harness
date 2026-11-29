//! The threads highlighting code later run below the UI that starts them,
//! since no frame waits for them.

#![cfg(target_os = "linux")]

use aura_app::priority::{helper_thread_start, runtime_nice};
use aura_exec_tools::priority::this_thread_nice;
use aura_ui_terminal::components::{syntax, GrowingCodeBlock};
use aura_ui_terminal::Theme;

/// The nice level of this process's thread named `name`.
fn nice_of_thread(name: &str) -> Option<i32> {
    let tasks = std::fs::read_dir("/proc/self/task").ok()?;
    tasks.flatten().find_map(|task| {
        let comm = std::fs::read_to_string(task.path().join("comm")).ok()?;
        // The kernel keeps 15 bytes of a thread's name.
        if comm.trim_end().is_empty() || !name.starts_with(comm.trim_end()) {
            return None;
        }
        let stat = std::fs::read_to_string(task.path().join("stat")).ok()?;
        let fields = &stat[stat.rfind(')')? + 1..];
        fields.split_whitespace().nth(16)?.parse().ok()
    })
}

#[test]
fn threads_highlighting_code_later_run_below_the_ui() {
    syntax::on_thread_start(helper_thread_start());
    let theme = Theme::cyber();
    let mut block = GrowingCodeBlock::new("rust");
    syntax::highlight_later(true);
    for i in 0..200 {
        block.push_line(
            &format!("let line_{i} = \"{i}\"; // highlighted later"),
            &theme,
        );
    }
    block.draw(&mut Vec::new(), 0, (&[], false), (&theme, 100));
    syntax::highlight_later(false);
    syntax::wait_for_colors();

    let ui = this_thread_nice().expect("this thread's priority");
    assert_eq!(
        nice_of_thread("aura-highlight-0"),
        Some((ui + runtime_nice()).min(19))
    );
}
