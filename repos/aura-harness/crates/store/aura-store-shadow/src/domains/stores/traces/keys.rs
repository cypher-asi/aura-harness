//! The run each trace family's key belongs to, as `TraceStore` writes
//! them (`aura_store_db::traces`):
//!
//! - `trace_runs`: `meta/{run}` and `summary/{run}`;
//! - `trace_steps`: `{run}/{kind}/{n:020}`, `kind` one of `s`, `w`, `r`;
//! - `trace_index`: `{owner}/{run}`.
//!
//! Run ids and owners hold no `/` (`TraceStore` refuses them), so each
//! key splits at its slashes. A key that doesn't parse has no run: the
//! domain copies it as it is, never drops it.

/// The tag of a step key whose value is a kernel record row.
const RECORD_TAG: &str = "r";

/// What a `trace_runs` key holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RunPart {
    Meta,
    Summary,
}

/// The run and part of a `trace_runs` key.
pub(super) fn run_key(key: &[u8]) -> Option<(&str, RunPart)> {
    let key = std::str::from_utf8(key).ok()?;
    let (part, run) = key.split_once('/')?;
    let part = match part {
        "meta" => RunPart::Meta,
        "summary" => RunPart::Summary,
        _ => return None,
    };
    is_part(run).then_some((run, part))
}

/// The run of a `trace_steps` key, and whether it is a record row.
pub(super) fn step_key(key: &[u8]) -> Option<(&str, bool)> {
    let key = std::str::from_utf8(key).ok()?;
    let mut parts = key.split('/');
    let (run, tag, n) = (parts.next()?, parts.next()?, parts.next()?);
    let known = matches!(tag, "s" | "w" | RECORD_TAG);
    let numbered = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    (parts.next().is_none() && is_part(run) && known && numbered)
        .then_some((run, tag == RECORD_TAG))
}

/// The owner and run of a `trace_index` key.
pub(super) fn index_key(key: &[u8]) -> Option<(&str, &str)> {
    let key = std::str::from_utf8(key).ok()?;
    let (owner, run) = key.split_once('/')?;
    (is_part(owner) && is_part(run)).then_some((owner, run))
}

/// A run id or owner: non-empty, no `/`.
fn is_part(part: &str) -> bool {
    !part.is_empty() && !part.contains('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_keys_name_their_run_and_part() {
        assert_eq!(run_key(b"meta/r1"), Some(("r1", RunPart::Meta)));
        assert_eq!(run_key(b"summary/r1"), Some(("r1", RunPart::Summary)));
        for bad in [&b"other/r1"[..], b"meta/", b"meta/a/b", b"meta", b"\xff/r1"] {
            assert_eq!(run_key(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn step_keys_name_their_run_and_say_which_are_record_rows() {
        assert_eq!(step_key(b"r1/s/00000000000000000003"), Some(("r1", false)));
        assert_eq!(step_key(b"r1/w/00000000000000000003"), Some(("r1", false)));
        assert_eq!(step_key(b"r1/r/00000000000000000003"), Some(("r1", true)));
        for bad in [
            &b"r1/x/00000000000000000003"[..],
            b"r1/r/",
            b"r1/r/12a",
            b"/r/1",
            b"r1/r/1/2",
            b"r1",
        ] {
            assert_eq!(step_key(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn index_keys_name_their_owner_and_run() {
        assert_eq!(index_key(b"ab01/r1"), Some(("ab01", "r1")));
        for bad in [&b"ab01/"[..], b"/r1", b"ab01/r1/x", b"ab01"] {
            assert_eq!(index_key(bad), None, "{bad:?}");
        }
    }
}
