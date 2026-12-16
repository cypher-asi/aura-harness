//! [`reset_in`]: when a plan or credit limit resets, read from its
//! error.

use super::MINUTE_MS;

/// How long until the limit `why` names resets, in milliseconds, from
/// its `resets in 1d 3h`. That wording rounds down
/// ([`aura_core_types::time::format_duration`]), so this adds one of its
/// smallest unit: a hold never ends before the reset.
pub(crate) fn reset_in(why: &str) -> Option<u64> {
    let (_, rest) = why.split_once("resets in ")?;
    let (mut total, mut smallest) = (0u64, None);
    for word in rest.split_whitespace() {
        let word = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        let Some(unit) = word.chars().next_back().and_then(unit_ms) else {
            break;
        };
        let Ok(count) = word[..word.len() - 1].parse::<u64>() else {
            break;
        };
        total = total.saturating_add(count.saturating_mul(unit));
        smallest = Some(unit);
    }
    smallest.map(|unit| total.saturating_add(unit))
}

/// Milliseconds in a `format_duration` unit.
fn unit_ms(unit: char) -> Option<u64> {
    match unit {
        'd' => Some(24 * 60 * MINUTE_MS),
        'h' => Some(60 * MINUTE_MS),
        'm' => Some(MINUTE_MS),
        's' => Some(1_000),
        _ => None,
    }
}
