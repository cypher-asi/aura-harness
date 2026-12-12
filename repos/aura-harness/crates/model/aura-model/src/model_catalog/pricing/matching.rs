//! Which row of the price table a model id names: its own, a dated
//! snapshot's, or, for a model the table does not list, the closest
//! relative's; and the log of ids that have none.
//!
//! Invariants:
//!
//! - A fallback stays inside one model line: the same family words and
//!   the same major version (`claude-opus-4-9` -> Opus 4.8,
//!   `gpt-5-1-codex-mini` -> GPT-5 mini). A new major version or family
//!   (`claude-opus-9`) is unknown, not priced as some other model.
//! - The unpriced log holds at most [`MAX_NOTED`] ids, so a stream of
//!   odd names cannot grow it without bound; a poisoned lock is
//!   recovered, since the set only suppresses repeated log lines.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use super::super::{backend_for, is_snapshot_of, ModelBackend};
use super::table::PRICES;
use super::Price;

/// Name words that mark a variant billed like its base model, dropped
/// when looking for a relative (`gemini-3-1-pro-preview` -> Gemini 3.1
/// Pro). Words that change the price (`mini`, `pro`, `flash`) stay.
const VARIANT_WORDS: &[&str] = &[
    "preview",
    "latest",
    "exp",
    "experimental",
    "thinking",
    "instruct",
    "chat",
    "codex",
    "max",
    "reasoning",
];

/// Paths Fireworks serves models under, as aura-gateway's answers name
/// them (`accounts/fireworks/models/kimi-k2p5`).
const FIREWORKS_PATHS: &[&str] = &["accounts/fireworks/models/", "accounts/fireworks/routers/"];

/// Most unpriced model ids logged in one process.
const MAX_NOTED: usize = 256;

/// Unpriced model ids already logged.
static NOTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// `key` (a [`model_key`](super::super::model_key)) spelled the way the
/// table spells it: a Fireworks path loses its prefix and writes a
/// version's `p` as `-` (`accounts/fireworks/models/glm-5p1` ->
/// `glm-5-1`). Any other key is returned as it is.
pub(super) fn price_key(key: &str) -> Cow<'_, str> {
    match FIREWORKS_PATHS
        .iter()
        .find_map(|path| key.strip_prefix(path))
    {
        Some(name) => Cow::Owned(fireworks_versions(name)),
        None => Cow::Borrowed(key),
    }
}

/// `name` with every `p` between two digits as `-` (`kimi-k2p5` ->
/// `kimi-k2-5`).
fn fireworks_versions(name: &str) -> String {
    let bytes = name.as_bytes();
    let is_digit_at = |at: Option<usize>| {
        at.and_then(|at| bytes.get(at))
            .is_some_and(u8::is_ascii_digit)
    };
    name.char_indices()
        .map(|(at, c)| {
            let in_version =
                c == 'p' && is_digit_at(at.checked_sub(1)) && is_digit_at(Some(at + 1));
            if in_version {
                '-'
            } else {
                c
            }
        })
        .collect()
}

/// The price of the row naming `key` or one of its dated snapshots.
pub(super) fn exact_price(key: &str) -> Option<Price> {
    PRICES
        .iter()
        .find(|row| row.names.iter().any(|name| is_snapshot_of(key, name)))
        .map(|row| row.price)
}

/// The price of `key`'s closest relative in the table: the row of its
/// name without variant words and date tags, else the nearest version
/// of its model line. `None` when its line has no row.
pub(super) fn closest_price(key: &str) -> Option<Price> {
    let base = base_name(key);
    exact_price(&base).or_else(|| nearest_version(&base))
}

/// `key` without [`VARIANT_WORDS`] and without everything from its
/// first date tag on (`deepseek-v4-pro-0813` -> `deepseek-v4-pro`).
fn base_name(key: &str) -> String {
    key.split('-')
        .take_while(|part| !is_date_tag(part))
        .filter(|part| !VARIANT_WORDS.contains(part))
        .collect::<Vec<_>>()
        .join("-")
}

/// Whether a name segment is a date or a date tag (`20251001`, `0813`).
fn is_date_tag(part: &str) -> bool {
    part.len() >= 4 && part.bytes().all(|b| b.is_ascii_digit())
}

/// The price of the version nearest `base`'s among the rows of its
/// family and major version; between two as near, the later one.
fn nearest_version(base: &str) -> Option<Price> {
    let (family, version) = family_version(base)?;
    PRICES
        .iter()
        .flat_map(|row| row.names.iter().map(move |name| (*name, row.price)))
        .filter_map(|(name, price)| {
            let (row_family, row_version) = family_version(name)?;
            let same_line = row_family == family && row_version.first() == version.first();
            let rank = (
                version_distance(&version, &row_version),
                Reverse(row_version),
            );
            same_line.then_some((rank, price))
        })
        .min_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, price)| price)
}

/// How far apart two versions of one major version are, minor number
/// first; a missing number counts as 0 (`5` is `5.0`).
fn version_distance(a: &[u32], b: &[u32]) -> Vec<u32> {
    (1..a.len().max(b.len()))
        .map(|at| {
            let number = |version: &[u32]| version.get(at).copied().unwrap_or(0);
            number(a).abs_diff(number(b))
        })
        .collect()
}

/// The family `key` (a [`model_key`](super::super::model_key)) belongs
/// to and its version there: the words of its name, and the numbers
/// among them (`claude-sonnet-5-5` -> `claude-sonnet` 5.5,
/// `gpt-5-4-mini` -> `gpt-mini` 5.4). A dated snapshot's date is left
/// out. `None` when the name has no version.
pub(super) fn family_version(key: &str) -> Option<(String, Vec<u32>)> {
    let mut words = Vec::new();
    let mut version = Vec::new();
    for part in key.split('-') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            words.push(part);
        } else if part.len() >= 4 {
            break;
        } else {
            version.push(part.parse().ok()?);
        }
    }
    (!version.is_empty()).then(|| (words.join("-"), version))
}

/// Log, once per process, that calls to `model` have no list price, so
/// the id can be added to the table. Local models are free, not
/// unpriced, and are never logged. Returns whether this call logged it.
pub fn note_unpriced_model(model: &str) -> bool {
    if model.trim().is_empty() || backend_for(model) == ModelBackend::Local {
        return false;
    }
    let mut noted = NOTED.lock().unwrap_or_else(PoisonError::into_inner);
    if noted.len() >= MAX_NOTED || !noted.insert(model.to_string()) {
        return false;
    }
    tracing::warn!(
        model,
        "no list price for this model: its calls are left out of the session cost \
         until it is added to aura-model's price table (model_catalog/pricing/table.rs)"
    );
    true
}
