//! Paths into the merge queue's work folder, shortened for the screen.
//!
//! A queue check runs in a worktree under the runner's work folder, so
//! cargo names every crate by an absolute path such as
//! `/home/boxd/aura-queue/8ca31cee/work/repo-1e3d4a3f4457700b/worktree/repos/aura-harness/crates/x`.
//! Only what follows the worktree says anything: the path in the repo.
//!
//! A work folder is the component `<name>-<16 hex digits>` that the
//! queue names its folders by (`aura-exec-merge-queue`'s
//! `repo.rs::work_name`). A path through one is shortened when the next
//! component is
//!
//! - `worktree` or `worker-N`: to the path after it (`.` for the
//!   worktree itself);
//! - `cargo-target`: to `cargo-target/…`.
//!
//! Anything else is left as written: a path in a repo that merely holds
//! a `worktree` folder, a relative path, a URL, a Windows path.

use std::borrow::Cow;

/// The queue's main worktree, in its work folder.
const WORKTREE: &str = "worktree";
/// A check worker's worktree, `worker-N`.
const WORKER: &str = "worker-";
/// The checks' build cache, in the work folder.
const CHECK_CACHE: &str = "cargo-target";
/// Hex digits of the hash a work folder's name ends with.
const HASH_DIGITS: usize = 16;

/// `line` with each path through a queue work folder shortened; the
/// line itself, borrowed, when it holds none.
pub(crate) fn short_paths(line: &str) -> Cow<'_, str> {
    if !line.contains('/') {
        return Cow::Borrowed(line);
    }
    let mut out = String::new();
    let mut copied = 0;
    for (start, end) in absolute_paths(line) {
        if let Some(kept) = kept_part(&line[start..end]) {
            out.push_str(&line[copied..start]);
            out.push_str(kept);
            copied = end;
        }
    }
    if copied == 0 {
        return Cow::Borrowed(line);
    }
    out.push_str(&line[copied..]);
    Cow::Owned(out)
}

/// Byte ranges of the absolute paths in `line`: a `/` at the start of a
/// word, or after an opening bracket, quote, `=`, `,` or `<`, up to the
/// next whitespace, closing bracket or quote.
fn absolute_paths(line: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let at = from + line.get(from..)?.find('/')?;
        let opens = line[..at].chars().next_back().is_none_or(opens_path);
        let end = line[at..].find(closes_path).map_or(line.len(), |n| at + n);
        from = end;
        if opens {
            return Some((at, end));
        }
    })
}

fn opens_path(c: char) -> bool {
    c.is_whitespace() || "([`'\"=,<".contains(c)
}

fn closes_path(c: char) -> bool {
    c.is_whitespace() || ")]`'\",>".contains(c)
}

/// What of `path` to show, when it goes through a work folder.
fn kept_part(path: &str) -> Option<&str> {
    let mut at = 0;
    for part in path.split('/') {
        let next_at = at + part.len() + 1;
        if is_work_folder(part) {
            let rest = path.get(next_at..).unwrap_or_default();
            let (next, tail) = rest.split_once('/').unwrap_or((rest, ""));
            if next == CHECK_CACHE {
                return Some(rest);
            }
            if next == WORKTREE || is_worker(next) {
                let tail = tail.trim_start_matches('/');
                return Some(if tail.is_empty() { "." } else { tail });
            }
        }
        at = next_at;
    }
    None
}

/// Whether `part` is named as the queue names a work folder:
/// `<name>-<16 hex digits>`.
fn is_work_folder(part: &str) -> bool {
    part.rsplit_once('-').is_some_and(|(name, hash)| {
        !name.is_empty() && hash.len() == HASH_DIGITS && hash.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Whether `part` is a check worker's worktree, `worker-N`.
fn is_worker(part: &str) -> bool {
    part.strip_prefix(WORKER)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
