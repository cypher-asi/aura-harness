//! The build slot a `run_command` that builds with Cargo runs under
//! ([`crate::build_slots`]), so the builds of every agent on this
//! computer run a few at a time.
//!
//! The slot is taken before the command starts, so the wait is not part
//! of the command's timeout, and a turn that is stopped stops the wait.
//! A foreground command holds it until its call returns. A background
//! command holds it until its process is gone, as far as that can be
//! seen: on Linux, where `/proc` tells; elsewhere it is freed at once.

use super::args::RunArgs;
use crate::build_slots::{BuildSlot, BuildSlots, MAX_WAIT};
use aura_core_types::ToolResult;
use std::time::Duration;

/// The Cargo subcommands that compile.
const BUILD_VERBS: &[&str] = &[
    "build", "b", "check", "c", "clippy", "test", "t", "nextest", "run", "r", "doc", "bench",
    "rustc", "install", "llvm-cov",
];

/// How often a background build's process is looked for.
const WATCH_EVERY: Duration = Duration::from_secs(2);
/// The longest a background build keeps its slot: a server started with
/// `cargo run` never ends, and must not keep a slot for good.
const BACKGROUND_HOLD: Duration = Duration::from_secs(30 * 60);

/// The slot `args` runs under: one of `slots` when it builds with Cargo,
/// after waiting for it; `None` when it doesn't build or nothing is
/// capped.
pub(super) async fn take(args: &RunArgs, slots: Option<&BuildSlots>) -> Option<BuildSlot> {
    let slots = slots?;
    if !builds(args) {
        return None;
    }
    Some(slots.acquire(MAX_WAIT, tokio::time::sleep).await)
}

/// Whether `args` runs a Cargo build, directly or in its shell script.
fn builds(args: &RunArgs) -> bool {
    match (&args.shell_script, &args.program) {
        (Some(script), _) => script_builds(script),
        (None, Some(program)) => {
            is_cargo(program) && builds_with(args.cmd_args.iter().map(String::as_str))
        }
        (None, None) => false,
    }
}

/// Whether `word` names the `cargo` binary.
fn is_cargo(word: &str) -> bool {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    stem.eq_ignore_ascii_case("cargo")
}

/// Whether the arguments after `cargo` start a build: the first one that
/// is neither a toolchain (`+nightly`) nor a flag is a build verb.
fn builds_with<'a>(mut args: impl Iterator<Item = &'a str>) -> bool {
    args.find(|arg| !arg.starts_with(['+', '-']))
        .is_some_and(|verb| BUILD_VERBS.contains(&verb))
}

/// Whether a shell script runs a Cargo build anywhere in it. It reads
/// words, not shell: a `cargo` followed by a build verb counts wherever
/// it stands, which at worst makes a command that only prints it wait.
fn script_builds(script: &str) -> bool {
    let words: Vec<&str> = script
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')'))
        .filter(|word| !word.is_empty())
        .collect();
    words
        .iter()
        .enumerate()
        .any(|(at, word)| is_cargo(word) && builds_with(words.iter().skip(at + 1).take(4).copied()))
}

/// Note on `result` how long its command waited for `slot`, when it did.
pub(super) fn annotate(result: ToolResult, slot: Option<&BuildSlot>) -> ToolResult {
    match slot.map(BuildSlot::waited) {
        Some(waited) if waited >= Duration::from_secs(1) => {
            result.with_metadata("build_slot_wait_secs", waited.as_secs().to_string())
        }
        _ => result,
    }
}

/// Keep `slot` until the background process `pid` is gone, or for
/// [`BACKGROUND_HOLD`] at most.
pub(super) fn hold_while_running(slot: Option<BuildSlot>, pid: u32) {
    let Some(slot) = slot.filter(BuildSlot::is_held) else {
        return;
    };
    let watch = move || {
        let started = std::time::Instant::now();
        while is_running(pid) && started.elapsed() < BACKGROUND_HOLD {
            std::thread::sleep(WATCH_EVERY);
        }
        drop(slot);
    };
    let started = std::thread::Builder::new()
        .name("aura-build-slot".to_string())
        .spawn(watch);
    if let Err(error) = started {
        // The closure, and the slot in it, is dropped with the error.
        tracing::debug!(%error, "No thread to hold a background build's slot");
    }
}

/// Whether process `pid` is still there, where that can be told.
fn is_running(pid: u32) -> bool {
    cfg!(target_os = "linux") && std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(program: &str, args: &[&str]) -> RunArgs {
        RunArgs {
            cwd: None,
            timeout_ms: 1_000,
            allow_shell: false,
            shell_script: None,
            program: Some(program.to_string()),
            cmd_args: args.iter().map(ToString::to_string).collect(),
            tty_cols: None,
            background: false,
        }
    }

    fn script(script: &str) -> RunArgs {
        RunArgs {
            shell_script: Some(script.to_string()),
            program: None,
            ..program("", &[])
        }
    }

    #[test]
    fn cargo_commands_that_compile_are_builds() {
        let cases: &[(&str, &[&str], bool)] = &[
            ("cargo", &["build"], true),
            ("cargo", &["clippy", "--workspace"], true),
            ("cargo", &["+nightly", "test", "-p", "x"], true),
            ("cargo", &["--locked", "check"], true),
            ("/home/u/.cargo/bin/cargo", &["nextest", "run"], true),
            ("cargo", &["fmt"], false),
            ("cargo", &["metadata"], false),
            ("cargo", &[], false),
            ("git", &["build"], false),
            ("rg", &["cargo", "build"], false),
        ];
        for (name, args, expected) in cases {
            assert_eq!(builds(&program(name, args)), *expected, "{name} {args:?}");
        }
    }

    #[test]
    fn a_shell_script_that_runs_a_cargo_build_is_one() {
        let cases = [
            ("cargo test -p aura-app", true),
            ("cd repos/aura-harness && cargo clippy --workspace", true),
            (
                "(RUSTFLAGS=-Dwarnings cargo +stable build 2>&1)|tail -5",
                true,
            ),
            ("cargo fmt --all && git status", false),
            ("cargo fmt; cargo check", true),
            ("ls target; echo build", false),
            ("echo cargo", false),
        ];
        for (text, expected) in cases {
            assert_eq!(builds(&script(text)), expected, "{text}");
        }
    }

    #[tokio::test]
    async fn only_a_build_takes_a_slot_and_only_when_capped() {
        let dir = tempfile::tempdir().unwrap();
        let slots = BuildSlots::new(dir.path(), 1);
        assert!(take(&program("cargo", &["build"]), None).await.is_none());
        assert!(take(&program("ls", &[]), Some(&slots)).await.is_none());
        let held = take(&program("cargo", &["build"]), Some(&slots)).await;
        assert!(held.as_ref().is_some_and(BuildSlot::is_held));
        assert!(slots.try_acquire().unwrap().is_none(), "the build has it");
        drop(held);
        assert!(slots.try_acquire().unwrap().is_some());
    }

    #[tokio::test]
    async fn a_second_build_waits_for_the_first_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let slots = BuildSlots::new(dir.path(), 1);
        let first = take(&program("cargo", &["build"]), Some(&slots)).await;
        let args = script("cargo test");
        let second = take(&args, Some(&slots));
        tokio::pin!(second);
        let early = tokio::time::timeout(Duration::from_millis(100), &mut second).await;
        assert!(early.is_err(), "still waiting");
        drop(first);
        let got = tokio::time::timeout(Duration::from_secs(30), second).await;
        assert!(got.is_ok_and(|slot| slot.is_some_and(|slot| slot.is_held())));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_background_build_keeps_its_slot_until_its_process_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let slots = BuildSlots::new(dir.path(), 1);
        let slot = slots.try_acquire().unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        hold_while_running(slot, child.id());
        assert!(slots.try_acquire().unwrap().is_none(), "held while it runs");
        child.kill().unwrap();
        child.wait().unwrap();
        let freed = slots.acquire_blocking(Duration::from_secs(30));
        assert!(freed.is_held(), "freed once it is gone");
    }

    #[test]
    fn a_slot_got_at_once_is_not_noted_on_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let slots = BuildSlots::new(dir.path(), 1);
        let quick = slots.try_acquire().unwrap();
        let plain = annotate(ToolResult::success("run_command", "ok"), quick.as_ref());
        assert!(!plain.metadata.contains_key("build_slot_wait_secs"));
        assert!(!is_running(u32::MAX));
    }
}
