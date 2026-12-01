//! Secrets kept out of the app's log.
//!
//! # Invariant
//!
//! Every line goes through [`mask`] before it reaches the file: API keys,
//! bearer and other tokens, passwords, private keys and the credentials
//! of a connection URL (`DATABASE_URL` and the like) become
//! `[redacted]`. A log line is what `tracing` formatted, so a secret in
//! an error, a field or a message is masked alike.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

/// What a secret reads as in the log.
const REDACTED: &str = "[redacted]";

/// The patterns, compiled once; each match's group `keep` (when present)
/// stays, the rest becomes [`REDACTED`].
fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            // A private key, whole.
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
            // user:password@ in a URL (postgres://, mysql://, redis://, https://).
            r"(?P<keep>[a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]*:)[^\s@/]+@",
            // Authorization: Bearer / Basic / token …
            r"(?i)(?P<keep>\b(?:bearer|basic|token)\s+)[A-Za-z0-9._~+/=-]{8,}",
            // key=value and "key": "value" for secret-sounding names.
            // A name ending in the secret word (`token`, `boxd_token`,
            // `api_key`, `DATABASE_URL`), not a count like `tokens`.
            r#"(?i)(?P<keep>\b(?:[A-Z0-9]+_)*(?:api[_-]?key|secret|token|password|passwd|credentials?|database_url|dsn)\b\s*["']?\s*[:=]\s*["']?)[^\s"',}]{4,}"#,
            // Well-known key shapes, wherever they stand.
            r"\b(?:sk-(?:ant-|proj-)?[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[abprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,})",
            // A JSON web token.
            r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        ]
        .iter()
        .filter_map(|pattern| Regex::new(pattern).ok())
        .collect()
    })
}

/// `line` with every secret in it [`REDACTED`].
pub(super) fn mask(line: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(line);
    for pattern in patterns() {
        if !pattern.is_match(&out) {
            continue;
        }
        let masked = pattern
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let keep = caps.name("keep").map_or("", |m| m.as_str());
                let tail = if caps[0].ends_with('@') { "@" } else { "" };
                format!("{keep}{REDACTED}{tail}")
            })
            .into_owned();
        out = Cow::Owned(masked);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked_and_the_rest_kept() {
        let cases = [
            (
                "connecting to DATABASE_URL=postgres://aura:hunter2secret@db.internal:5432/aura",
                "connecting to DATABASE_URL=[redacted]",
            ),
            (
                "pool error: postgres://aura:hunter2secret@db.internal:5432/aura refused",
                "pool error: postgres://aura:[redacted]@db.internal:5432/aura refused",
            ),
            (
                "request failed header=\"Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl\"",
                "request failed header=\"Authorization: Bearer [redacted]\"",
            ),
            (
                "anthropic call api_key=sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUV status=401",
                "anthropic call api_key=[redacted] status=401",
            ),
            ("pushing with ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123 failed", "pushing with [redacted] failed"),
            ("{\"boxd_token\": \"bxd_live_9f8e7d6c5b4a\"}", "{\"boxd_token\": \"[redacted]\"}"),
            ("BOXD_API_KEY=bxd_k_1234567890", "BOXD_API_KEY=[redacted]"),
            ("aws key AKIAIOSFODNN7EXAMPLE leaked", "aws key [redacted] leaked"),
        ];
        for (line, masked) in cases {
            assert_eq!(mask(line), masked, "{line}");
        }
    }

    #[test]
    fn a_private_key_is_masked_whole() {
        let line = "key -----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY----- end";
        assert_eq!(mask(line), "key [redacted] end");
    }

    #[test]
    fn ordinary_lines_are_left_as_they_are() {
        let lines = [
            "aura terminal app started log=/home/u/.aura/logs/aura.log version=0.1.0",
            "cloud turn finished agent=1a2b3c tokens=1234 cost_usd=0.02",
            "https://github.com/cypher-asi/aura-harness/pull/277 merged",
            "the token budget is 2000",
            "secrets_loaded=3 tokens_in=1200",
        ];
        for line in lines {
            assert!(
                matches!(mask(line), Cow::Borrowed(_)),
                "{line}: {}",
                mask(line)
            );
        }
    }
}
