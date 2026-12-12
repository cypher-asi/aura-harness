//! The moonshot rate cards.

use super::{group, rate, RateGroup};

/// Moonshot Kimi K3 direct API pricing. Cache-aware requests carry an
/// explicit cost override from aura-gateway; these base rates cover balance
/// checks, reserves, and non-cached fallback calculation.
pub(super) const RATES: &[RateGroup] = &[group(
    "moonshot",
    rate(300, 1500),
    &["aura-kimi-k3", "kimi-k3", "moonshot/kimi-k3"],
)];
