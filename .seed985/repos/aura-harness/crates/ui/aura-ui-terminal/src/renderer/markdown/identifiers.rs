//! Identifiers in prose: file paths, branch names, commit hashes, queue
//! ids and PR numbers, which the chat draws as terminal text
//! (`design::terminal_text`) rather than as words.
//!
//! Detection is by shape alone and leans to leaving text as prose: a
//! token that could be an ordinary word (`and/or`, `e.g.`, `v1.2.3`,
//! `example.com`, `1234567`) stays prose. Agent codes are not found here;
//! they need the app's list of agents (`app::agent_links`). GitHub's
//! `owner/repo#12` and `github.com/...` are found too (`repo_refs`).

use std::ops::Range;

/// Opening punctuation a token may be wrapped in.
const LEADING: &[char] = &['(', '[', '{', '"', '\'', '<'];

/// Closing punctuation a token may be followed by.
const TRAILING: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '>'];

/// File extensions a name with no `/` must end in to be read as a file.
const EXTENSIONS: &[&str] = &[
    "rs", "toml", "md", "json", "yaml", "yml", "lock", "ts", "tsx", "js", "jsx", "py", "sh", "txt",
    "html", "css", "go", "c", "h", "cpp", "sql", "png", "jpg", "svg", "pdf", "csv", "log", "proto",
    "wasm",
];

/// The byte ranges of `text` that are identifiers, in order.
pub(crate) fn identifier_ranges(text: &str) -> Vec<Range<usize>> {
    tokens(text)
        .filter_map(|range| {
            let token = &text[range.clone()];
            let start = token.len() - token.trim_start_matches(LEADING).len();
            let inner = token[start..].trim_end_matches(TRAILING);
            let range = range.start + start..range.start + start + inner.len();
            is_identifier(inner).then_some(range)
        })
        .collect()
}

/// The byte ranges of `text`'s whitespace-separated tokens.
fn tokens(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = None;
    text.char_indices()
        .chain(std::iter::once((text.len(), ' ')))
        .filter_map(move |(at, c)| match (c.is_whitespace(), start) {
            (true, Some(from)) => {
                start = None;
                Some(from..at)
            }
            (false, None) => {
                start = Some(at);
                None
            }
            _ => None,
        })
}

/// Whether `token`, its punctuation trimmed, is an identifier.
fn is_identifier(token: &str) -> bool {
    !token.is_empty()
        && (is_queue_id(token)
            || is_pr_number(token)
            || is_commit_hash(token)
            || is_path(token)
            || owned_file_path(token).is_some()
            || super::repo_refs::is_github_ref(token))
}

/// `q1061`: a lowercase `q` and two or more digits.
fn is_queue_id(token: &str) -> bool {
    token
        .strip_prefix('q')
        .is_some_and(|digits| digits.len() >= 2 && all_digits(digits))
}

/// `#424`: a `#` and two or more digits.
fn is_pr_number(token: &str) -> bool {
    token
        .strip_prefix('#')
        .is_some_and(|digits| digits.len() >= 2 && all_digits(digits))
}

/// A short or full commit hash: lowercase hex with a digit and a letter
/// in it, and not a number in scientific notation (`1e10000`).
fn is_commit_hash(token: &str) -> bool {
    let length = (7..=40).contains(&token.len()) || token.len() == 64;
    let hex = token
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let digit = token.bytes().any(|b| b.is_ascii_digit());
    let letter = token.bytes().any(|b| b.is_ascii_lowercase());
    length && hex && digit && letter && !is_scientific(token)
}

/// `1e10000`: digits, one `e`, digits.
fn is_scientific(token: &str) -> bool {
    token
        .split_once('e')
        .is_some_and(|(mantissa, exponent)| all_digits(mantissa) && all_digits(exponent))
}

/// File names with no extension that still name a file.
const FILE_NAMES: &[&str] = &["Makefile", "Dockerfile", "Justfile", "LICENSE"];

/// The file `token` names, its punctuation trimmed, and the line after
/// it (`src/lib.rs:42`, `src/lib.rs:42:7`): a path as [`is_path`] reads
/// one whose last segment is a file's name, with an extension, a known
/// name or a dotfile's. A directory (`docs/`), a branch name
/// (`aura/x-rus401`) or a path from the home folder (`~/x.rs`, which no
/// workspace holds) names no file.
pub(crate) fn file_path(token: &str) -> Option<(&str, Option<usize>)> {
    if !is_path(token) || token.starts_with('~') {
        return None;
    }
    let (path, position) = token.split_once(':').unwrap_or((token, ""));
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_file = !name.is_empty()
        && (extension(name).is_some() || is_dotfile(name) || FILE_NAMES.contains(&name));
    if !is_file || is_library(name) {
        return None;
    }
    let line = position
        .split(':')
        .next()
        .and_then(|line| line.parse().ok());
    Some((path, line))
}

/// A file in a named agent's checkout, `RUS765:src/lib.rs:42`: an agent
/// code, a colon, then a path [`file_path`] reads. Returns the code, the
/// path and its line. The code is a link's owner (`app::file_links`).
pub(crate) fn owned_file_path(token: &str) -> Option<(&str, &str, Option<usize>)> {
    let (code, rest) = token.split_once(':')?;
    if !crate::app::agent_links::is_code(code) {
        return None;
    }
    let (path, line) = file_path(rest)?;
    Some((code, path, line))
}

/// A file path or branch name, with an optional `:line[:col]` after it.
pub(super) fn is_path(token: &str) -> bool {
    let (path, position) = token.split_once(':').unwrap_or((token, ""));
    let position_ok = position.is_empty()
        || (position.split(':').all(all_digits) && position.split(':').count() <= 2);
    let chars_ok = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._~@+/-".contains(&b));
    if !position_ok || !chars_ok || !path.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    if path.contains('/') {
        is_slashed_path(path)
    } else {
        is_file_name(path) || is_dotfile(path)
    }
}

/// A path with a `/` in it that reads as one rather than as words joined
/// by a slash (`and/or`, `TCP/IP`).
fn is_slashed_path(path: &str) -> bool {
    let rooted = ["/", "./", "../", "~/"]
        .iter()
        .any(|root| path.starts_with(root));
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let last = segments.last().copied().unwrap_or_default();
    rooted
        || path.ends_with('/')
        || path.matches('/').count() >= 2
        || extension(last).is_some()
        || segments.iter().any(|segment| is_code_like(segment))
}

/// A segment only code names read like: one with `-` or `_`, or with a
/// lowercase letter and a digit (`chat-ids`, `rus401`).
fn is_code_like(segment: &str) -> bool {
    let joined = segment.contains(['-', '_']);
    let lower = segment.bytes().any(|b| b.is_ascii_lowercase());
    let digit = segment.bytes().any(|b| b.is_ascii_digit());
    joined || (lower && digit)
}

/// The extension of `name`: letters and digits after its last `.`, with
/// a letter among them and a stem before.
fn extension(name: &str) -> Option<&str> {
    let (stem, extension) = name.rsplit_once('.')?;
    let ok = !stem.is_empty()
        && !extension.is_empty()
        && extension.bytes().all(|b| b.is_ascii_alphanumeric())
        && extension.bytes().any(|b| b.is_ascii_alphabetic());
    ok.then_some(extension)
}

/// `Cargo.toml`: a name with a known file extension. A capitalised
/// `.js` name is a library's (`Node.js`), not a file.
fn is_file_name(name: &str) -> bool {
    let Some(ext) = extension(name) else {
        return false;
    };
    EXTENSIONS.contains(&ext) && !is_library(name)
}

/// `Node.js`: a capitalised `.js` name, a library's rather than a file.
fn is_library(name: &str) -> bool {
    extension(name) == Some("js") && name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// `.gitignore`: a dot and a lowercase name.
fn is_dotfile(name: &str) -> bool {
    name.strip_prefix('.').is_some_and(|rest| {
        rest.len() >= 2
            && rest.starts_with(|c: char| c.is_ascii_lowercase())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
    })
}

pub(super) fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}
