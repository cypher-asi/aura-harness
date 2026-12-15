//! Settling a Rust file whose conflicts are all in its `use` lists.
//!
//! rustfmt packs a braced `use` list into as few lines as fit, so a
//! branch adding one name rewraps the names around it, and two branches
//! that each add or drop a name in one list conflict though their changes
//! don't. [`merge`] merges the three sides with every list spread one name
//! per line ([`spread`]): names added or dropped apart then merge cleanly,
//! and a hunk whose lines are all one-line `use`s on every side keeps the
//! names either side added and drops those either side dropped
//! ([`settle_hunks`]). The lists are gathered back ([`gather`]) and the
//! caller formats the file with rustfmt.
//!
//! ## Invariants
//!
//! - A hunk with any line that isn't a one-line `use` makes the file a
//!   real conflict.
//! - A list no side changed is written back exactly as it was.
//! - A statement with a comment or a string in it is never spread.

use crate::error::QueueError;
use crate::git;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Most lines one `use` statement may span before it is left as it is.
const MAX_STATEMENT_LINES: usize = 1_000;

/// The spread lines of each list, joined, and the statement they came from.
type Originals = HashMap<String, String>;

/// Merge `base`, `ours` and `theirs` of a Rust file, settling conflicts
/// in its `use` lists ([`settle_hunks`]). `None` when a conflict is
/// anywhere else. The sides are merged in files written to `dir` and
/// removed again.
///
/// # Errors
/// git can't run `merge-file`, or the files can't be written or read.
pub async fn merge(
    dir: &Path,
    [base, ours, theirs]: [&str; 3],
    timeout: Duration,
) -> Result<Option<String>, QueueError> {
    if [base, ours, theirs].iter().any(|side| side.contains('\r')) {
        return Ok(None);
    }
    let mut originals = Originals::new();
    let spread_sides = [base, ours, theirs].map(|side| spread(side, &mut originals));
    let names = temp_names();
    let merged = write_and_merge(dir, &names, &spread_sides, timeout).await;
    for name in &names {
        // A leftover temp file is cleaned with the worktree next time.
        let _ = tokio::fs::remove_file(dir.join(name)).await;
    }
    Ok(merged?
        .and_then(|text| settle_hunks(&text))
        .map(|text| gather(&text, &originals)))
}

async fn write_and_merge(
    dir: &Path,
    names: &[String; 3],
    sides: &[String; 3],
    timeout: Duration,
) -> Result<Option<String>, QueueError> {
    for (name, text) in names.iter().zip(sides) {
        let path = dir.join(name);
        tokio::fs::write(&path, text)
            .await
            .map_err(|e| QueueError::io(&path, e))?;
    }
    merge_spread(dir, names, timeout).await
}

/// Unique names for the base, ours and theirs files of one merge.
fn temp_names() -> [String; 3] {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    ["base", "ours", "theirs"].map(|side| format!(".aura-queue-uses-{id}-{side}"))
}

/// `git merge-file --diff3` of the spread sides in `dir`: the merged
/// text, conflict markers and all; `None` when git failed otherwise.
async fn merge_spread(
    dir: &Path,
    [base, ours, theirs]: &[String; 3],
    timeout: Duration,
) -> Result<Option<String>, QueueError> {
    let merged = git::run(
        dir,
        &[
            "merge-file",
            "--diff3",
            "-q",
            "-L",
            "ours",
            "-L",
            "base",
            "-L",
            "theirs",
            ours,
            base,
            theirs,
        ],
        timeout,
    )
    .await?;
    let path = dir.join(ours);
    let text = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| QueueError::io(&path, e))?;
    if !merged.ok && !text.lines().any(|line| marker(line) == Some(Marker::Ours)) {
        tracing::debug!(stderr = %merged.stderr, "merge-file failed without a conflict");
        return Ok(None);
    }
    Ok(Some(text))
}

/// `source` with each braced `use` list spread one name per line
/// (`pub use app::{App};`), each list's lines and statement recorded in
/// `originals`.
pub fn spread(source: &str, originals: &mut Originals) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while let Some(&line) = lines.get(at) {
        let end = statement_end(&lines, at);
        let spread_lines = end.and_then(|end| spread_statement(&lines[at..=end]));
        match (end, spread_lines) {
            (Some(end), Some(spread_lines)) => {
                originals.insert(spread_lines.join("\n"), lines[at..=end].join("\n"));
                out.extend(spread_lines);
                at = end + 1;
            }
            _ => {
                out.push(line.to_string());
                at += 1;
            }
        }
    }
    with_ending(out.join("\n"), source)
}

/// `text` with each run of spread lines of one list gathered back into
/// one statement: the statement it was spread from, when it is unchanged.
pub fn gather(text: &str, originals: &Originals) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while let Some(&line) = lines.get(at) {
        let Some((prefix, _)) = spread_line(line) else {
            out.push(line.to_string());
            at += 1;
            continue;
        };
        let run = lines[at..]
            .iter()
            .take_while(|next| spread_line(next).is_some_and(|(p, _)| p == prefix))
            .count();
        let group = &lines[at..at + run];
        match originals.get(&group.join("\n")) {
            Some(original) => out.push(original.clone()),
            None => {
                let items: Vec<&str> = group
                    .iter()
                    .filter_map(|line| spread_line(line).map(|(_, item)| item))
                    .collect();
                out.push(format!("{prefix}{{{}}};", items.join(", ")));
            }
        }
        at += run;
    }
    with_ending(out.join("\n"), text)
}

/// `text` with the trailing newline `like` has.
fn with_ending(mut text: String, like: &str) -> String {
    if like.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Settle each conflict hunk of `merged` (`merge-file --diff3` output)
/// whose lines are one-line `use`s on every side: ours, less what theirs
/// dropped, then what theirs added. `None` when a hunk has another line.
pub fn settle_hunks(merged: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    let mut hunk: Option<Hunk<'_>> = None;
    for line in merged.lines() {
        let Some(open) = hunk.as_mut() else {
            if marker(line) == Some(Marker::Ours) {
                hunk = Some(Hunk::default());
            } else {
                out.push(line);
            }
            continue;
        };
        match marker(line) {
            Some(Marker::Base) => open.side = Side::Base,
            Some(Marker::Theirs) => open.side = Side::Theirs,
            Some(Marker::End) => {
                out.extend(hunk.take()?.settle()?);
            }
            Some(Marker::Ours) => return None,
            None if !is_use_line(line) => return None,
            None => open.push(line),
        }
    }
    if hunk.is_some() {
        return None;
    }
    Some(with_ending(out.join("\n"), merged))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Ours,
    Base,
    Theirs,
    End,
}

/// The conflict marker `line` is, of `merge-file`'s default size.
fn marker(line: &str) -> Option<Marker> {
    let is = |sign: &str| line == sign || line.starts_with(&format!("{sign} "));
    if is("<<<<<<<") {
        Some(Marker::Ours)
    } else if is("|||||||") {
        Some(Marker::Base)
    } else if line == "=======" {
        Some(Marker::Theirs)
    } else if is(">>>>>>>") {
        Some(Marker::End)
    } else {
        None
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Side {
    #[default]
    Ours,
    Base,
    Theirs,
}

/// One conflict hunk's lines, by side.
#[derive(Debug, Default)]
struct Hunk<'a> {
    side: Side,
    ours: Vec<&'a str>,
    base: Vec<&'a str>,
    theirs: Vec<&'a str>,
}

impl<'a> Hunk<'a> {
    fn push(&mut self, line: &'a str) {
        match self.side {
            Side::Ours => self.ours.push(line),
            Side::Base => self.base.push(line),
            Side::Theirs => self.theirs.push(line),
        }
    }

    /// Ours, less what theirs dropped, then what theirs added; `None`
    /// without a base side (not `--diff3` output).
    fn settle(self) -> Option<Vec<&'a str>> {
        if self.side != Side::Theirs {
            return None;
        }
        let dropped_by_theirs =
            |line: &&str| self.base.contains(line) && !self.theirs.contains(line);
        let added_by_theirs = |line: &&str| !self.base.contains(line) && !self.ours.contains(line);
        let mut lines: Vec<&str> = self
            .ours
            .iter()
            .copied()
            .filter(|l| !dropped_by_theirs(l))
            .collect();
        lines.extend(self.theirs.iter().copied().filter(added_by_theirs));
        Some(lines)
    }
}

/// Whether `line` starts a `use` statement: `use`, `pub use` or
/// `pub(…) use`, at any indent.
fn starts_use(line: &str) -> bool {
    let line = line.trim_start();
    let rest = if let Some(rest) = line.strip_prefix("pub(") {
        rest.split_once(')')
            .map_or("", |(_, rest)| rest.trim_start())
    } else if let Some(rest) = line.strip_prefix("pub ") {
        rest.trim_start()
    } else {
        line
    };
    rest.starts_with("use ")
}

/// Whether `line` is a whole `use` statement with no comment in it.
fn is_use_line(line: &str) -> bool {
    starts_use(line) && line.trim_end().ends_with(';') && !has_comment_or_string(line)
}

fn has_comment_or_string(text: &str) -> bool {
    text.contains("//") || text.contains("/*") || text.contains('"')
}

/// The last line of the `use` statement starting at `lines[at]`: the
/// first from there to end in `;`. `None` when none starts there.
fn statement_end(lines: &[&str], at: usize) -> Option<usize> {
    if !starts_use(lines.get(at)?) {
        return None;
    }
    lines
        .iter()
        .enumerate()
        .skip(at)
        .take(MAX_STATEMENT_LINES)
        .find(|(_, line)| line.trim_end().ends_with(';'))
        .map(|(end, _)| end)
}

/// `statement`'s braced list as one line per name, in its indent:
/// `None` when it has no braced list, or a comment or string.
fn spread_statement(statement: &[&str]) -> Option<Vec<String>> {
    if statement.iter().any(|line| has_comment_or_string(line)) {
        return None;
    }
    let first = statement.first()?;
    let indent = &first[..first.len() - first.trim_start().len()];
    let joined = statement
        .iter()
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let open = joined.find('{')?;
    let body = joined[open + 1..].strip_suffix("};")?;
    let items = split_top_level(body)?;
    if items.is_empty() {
        return None;
    }
    let prefix = &joined[..open];
    Some(
        items
            .iter()
            .map(|item| format!("{indent}{prefix}{{{item}}};"))
            .collect(),
    )
}

/// The names of a list's body, split at its top-level commas, each
/// trimmed and with nested lists tightened (`b::{C, D}`). `None` when its
/// braces don't balance.
fn split_top_level(body: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in body.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                items.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    items.push(&body[start..]);
    Some(
        items
            .into_iter()
            .map(tighten)
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

/// `item` with its runs of whitespace one space, and none inside braces.
fn tighten(item: &str) -> String {
    item.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("{ ", "{")
        .replace(" }", "}")
        .replace(",}", "}")
}

/// A spread line's statement prefix (with its indent) and its one name:
/// `pub use app::{App};` is `("pub use app::", "App")`.
fn spread_line(line: &str) -> Option<(&str, &str)> {
    if !starts_use(line) || has_comment_or_string(line) {
        return None;
    }
    let open = line.find('{')?;
    let item = line[open + 1..].strip_suffix("};")?;
    split_top_level(item).filter(|items| items.len() == 1)?;
    Some((&line[..open], item))
}

/// The edition of the crate `path` (from `top`) is in, from the nearest
/// `Cargo.toml` with a `[package]`, through its workspace's when it
/// inherits it; `None` when no manifest under `top` says.
pub async fn edition(top: &Path, path: &str) -> Option<String> {
    let mut inherits = false;
    let mut folder = top.join(path).parent()?.to_path_buf();
    loop {
        if let Ok(text) = tokio::fs::read_to_string(folder.join("Cargo.toml")).await {
            if let Ok(manifest) = text.parse::<toml::Table>() {
                let package = manifest.get("package").and_then(|p| p.get("edition"));
                match package {
                    Some(toml::Value::String(edition)) if !inherits => {
                        return Some(edition.clone())
                    }
                    Some(toml::Value::Table(_)) => inherits = true,
                    _ => {}
                }
                let workspace = manifest
                    .get("workspace")
                    .and_then(|w| w.get("package"))
                    .and_then(|p| p.get("edition"))
                    .and_then(toml::Value::as_str);
                if let (true, Some(edition)) = (inherits, workspace) {
                    return Some(edition.to_string());
                }
            }
        }
        if folder == top || !folder.pop() || !folder.starts_with(top) {
            return None;
        }
    }
}

#[cfg(test)]
mod tests;
