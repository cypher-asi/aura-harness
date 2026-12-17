//! Values safe to put in a user-facing message: [`Ident`] and
//! [`MaskedTail`]. Message templates take only these, enums and numbers,
//! so provider reply text, tokens and stderr cannot reach a message.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A wire value that failed validation. It never echoes the value, which
/// may be a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("a name or id must be 1 to {max} letters, digits, '.', '_' or '-'", max = Ident::MAX_LEN)]
    InvalidIdent,
    #[error("a node token hash must be 64 lowercase hex characters")]
    InvalidTokenHash,
    #[error("a node token must be 64 lowercase hex characters")]
    InvalidNodeToken,
}

/// A name, id or code safe to show: a VM name, member code, build id,
/// snapshot name or plan provider. 1 to 64 ASCII letters, digits, `.`,
/// `_` and `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ident(String);

impl Ident {
    /// The longest identifier accepted.
    pub const MAX_LEN: usize = 64;

    /// `text` as an identifier, if every character is allowed.
    ///
    /// # Errors
    /// [`WireError::InvalidIdent`] when it is empty, too long or has another
    /// character.
    pub fn parse(text: &str) -> Result<Self, WireError> {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
        if text.is_empty() || text.len() > Self::MAX_LEN || !text.bytes().all(allowed) {
            return Err(WireError::InvalidIdent);
        }
        Ok(Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `text` if it is valid, else `fallback`, a constant the caller knows
    /// to be valid: for names read back from a record.
    #[must_use]
    pub fn parse_or(text: &str, fallback: &'static str) -> Self {
        Self::parse(text).unwrap_or_else(|_| Self(fallback.to_owned()))
    }
}

impl TryFrom<String> for Ident {
    type Error = WireError;

    fn try_from(text: String) -> Result<Self, WireError> {
        Self::parse(&text)
    }
}

impl From<Ident> for String {
    fn from(ident: Ident) -> Self {
        ident.0
    }
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The last lines of a node's output, with anything that looks secret
/// masked: what a message may quote of a log, stderr or command output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MaskedTail(String);

/// Key names whose value is always masked, matched case-insensitively
/// inside the key (`AURA_NODE_TOKEN=...`, `Authorization: Bearer ...`).
const SENSITIVE: [&str; 7] = [
    "token",
    "secret",
    "password",
    "key",
    "bearer",
    "authorization",
    "cookie",
];

const MASK: &str = "[masked]";

impl MaskedTail {
    /// Lines kept from the end of the output.
    pub const MAX_LINES: usize = 20;
    /// Characters kept of each line.
    pub const MAX_LINE_CHARS: usize = 160;
    /// A word this long with letters and digits is treated as a secret.
    const SECRET_LEN: usize = 32;

    /// The last [`Self::MAX_LINES`] non-empty lines of `output`, masked and
    /// cut to [`Self::MAX_LINE_CHARS`] characters each.
    #[must_use]
    pub fn from_output(output: &str) -> Self {
        let lines: Vec<String> = output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(mask_line)
            .collect();
        let start = lines.len().saturating_sub(Self::MAX_LINES);
        Self(lines.get(start..).unwrap_or_default().join("\n"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for MaskedTail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn mask_line(line: &str) -> String {
    let printable: String = line.chars().filter(|c| !c.is_control()).collect();
    let mut words = Vec::new();
    let mut mask_next = false;
    for word in printable.split_whitespace() {
        if mask_next {
            words.push(MASK.to_owned());
            mask_next = is_sensitive(word);
            continue;
        }
        mask_next = is_sensitive(word.trim_end_matches(':'));
        words.push(mask_word(word));
    }
    let joined = words.join(" ");
    match joined.char_indices().nth(MaskedTail::MAX_LINE_CHARS) {
        Some((cut, _)) => format!("{}…", &joined[..cut]),
        None => joined,
    }
}

fn mask_word(word: &str) -> String {
    if let Some((key, _)) = word.split_once('=') {
        if is_sensitive(key) {
            return format!("{key}={MASK}");
        }
    }
    if looks_secret(word) {
        return MASK.to_owned();
    }
    word.to_owned()
}

fn is_sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SENSITIVE.iter().any(|key| name.contains(key))
}

/// A long run of token characters with both letters and digits: a key, a
/// JWT, a hash or a generation. Paths and prose do not match.
fn looks_secret(word: &str) -> bool {
    let token_char = |c: char| c.is_ascii_alphanumeric() || "-_+/=.".contains(c);
    let core = word.trim_matches(|c: char| !token_char(c));
    core.len() >= MaskedTail::SECRET_LEN
        && core.chars().all(token_char)
        && core.chars().any(|c| c.is_ascii_digit())
        && core.chars().any(|c| c.is_ascii_alphabetic())
        && !core.starts_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_accept_names_and_refuse_text() {
        for good in ["aura-vm-3f2a", "RUS1002", "a.b_c-d", &"x".repeat(64)] {
            assert!(Ident::parse(good).is_ok(), "{good}");
        }
        for bad in ["", "two words", "a/b", "quote\"", "é", &"x".repeat(65)] {
            assert_eq!(Ident::parse(bad), Err(WireError::InvalidIdent), "{bad}");
        }
        let parsed: Result<Ident, _> = serde_json::from_str("\"has space\"");
        assert!(parsed.is_err());
    }

    #[test]
    fn tail_keeps_the_last_lines() {
        let output: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let tail = MaskedTail::from_output(&output);
        let lines: Vec<&str> = tail.as_str().lines().collect();
        assert_eq!(lines.len(), MaskedTail::MAX_LINES);
        assert_eq!(lines.first(), Some(&"line 10"));
        assert_eq!(lines.last(), Some(&"line 29"));
    }

    #[test]
    fn tail_masks_secrets() {
        let table = [
            ("AURA_NODE_TOKEN=abc123", "AURA_NODE_TOKEN=[masked]"),
            (
                "Authorization: Bearer abc.def",
                "Authorization: [masked] [masked]",
            ),
            ("password hunter2 ok", "password [masked] ok"),
            (
                "claim eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiIxIn0 done",
                "claim [masked] done",
            ),
            (
                "failed at /var/lib/aura/node.log",
                "failed at /var/lib/aura/node.log",
            ),
            ("exit status 1", "exit status 1"),
        ];
        for (line, shown) in table {
            assert_eq!(MaskedTail::from_output(line).as_str(), shown, "{line}");
        }
    }

    #[test]
    fn tail_cuts_long_lines_and_drops_control_characters() {
        let tail = MaskedTail::from_output(&format!("\u{1b}[31m{}", "a ".repeat(200)));
        let line = tail.as_str();
        assert!(!line.contains('\u{1b}'));
        assert_eq!(line.chars().count(), MaskedTail::MAX_LINE_CHARS + 1);
        assert!(line.ends_with('…'));
    }
}
