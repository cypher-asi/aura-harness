//! What a project build shows while cargo compiles: the crates compiled,
//! of about how many the last build on the base compiled, and which
//! folder's Cargo workspace it is in.

use std::path::Path;

use super::build::shown_command;
use super::fingerprint::build_folders;

/// Counts the `Compiling` and `Finished` lines of a build's output.
#[derive(Debug, Clone)]
pub(super) struct BuildWatch {
    /// What the build does, in order: one part per Cargo workspace it
    /// builds in turn, each ending at its `Finished` line.
    parts: Vec<String>,
    /// About how many crates it compiles, when known.
    expected: Option<u64>,
    compiled: u64,
    finished: usize,
}

impl BuildWatch {
    /// The watch of `command` in `project`'s workspace; the `default`
    /// build goes through each of [`build_folders`] in turn.
    pub(super) fn new(project: &Path, command: &str, default: bool) -> Self {
        let folders = if default {
            build_folders(project)
        } else {
            Vec::new()
        };
        let count = folders.len();
        let parts = match folders.as_slice() {
            [] if default => vec!["cargo test --no-run".to_string()],
            [] => vec![shown_command(command)],
            [folder] => vec![format!("cargo test --no-run in {folder}")],
            _ => folders
                .iter()
                .zip(1..)
                .map(|(folder, at)| format!("cargo test --no-run in {folder} ({at} of {count})"))
                .collect(),
        };
        Self {
            parts,
            expected: None,
            compiled: 0,
            finished: 0,
        }
    }

    /// This watch, for a build that compiles about `crates` crates.
    pub(super) fn expecting(self, crates: Option<u64>) -> Self {
        Self {
            expected: crates,
            ..self
        }
    }

    /// Take a line of the build's output on `builder`: the build's new
    /// waiting line when it is cargo's `Compiling` or `Finished`.
    pub(super) fn see(&mut self, line: &str, builder: &str) -> Option<String> {
        match line.split_whitespace().next() {
            Some("Compiling") => self.compiled += 1,
            Some("Finished") => self.finished += 1,
            _ => return None,
        }
        self.line(builder)
    }

    /// The build's waiting line on `builder`, once cargo has compiled a
    /// crate: `cargo test --no-run in repos/a (2 of 3): 1,690 of about
    /// 1,840 crates compiled, on b1`.
    fn line(&self, builder: &str) -> Option<String> {
        if self.compiled == 0 {
            return None;
        }
        let part = self.parts.get(self.finished).or(self.parts.last())?;
        let compiled = thousands(self.compiled);
        let count = match self.expected {
            Some(expected) if expected >= self.compiled => {
                format!(
                    "{compiled} of about {} crates compiled",
                    thousands(expected)
                )
            }
            _ if self.compiled == 1 => "1 crate compiled".to_string(),
            _ => format!("{compiled} crates compiled"),
        };
        Some(format!("{part}: {count}, on {builder}"))
    }

    /// The crates compiled so far.
    pub(super) fn compiled(&self) -> u64 {
        self.compiled
    }
}

/// `n` with its thousands apart: `1,840`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
