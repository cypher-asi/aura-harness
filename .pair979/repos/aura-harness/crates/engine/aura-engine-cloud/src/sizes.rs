//! The machine sizes an org may use, as boxd says at runtime: its quota
//! ceiling and any sizes an operator granted it.
//!
//! boxd has no call listing its size classes. They double from 1 vCPU /
//! 4 GiB, so the offer is that ladder up to the ceiling, plus the granted
//! sizes. A class boxd turns down anyway shows where it is used (a create
//! refused, or a machine that came up smaller), never hidden.

use aura_config::MachineSize;

/// The platform's ceiling when boxd names none (servers before it did).
pub const PLATFORM_CEILING: MachineSize = MachineSize::S8x32;

/// The sizes an org may ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeOffer {
    /// The largest size a request may name
    pub ceiling: MachineSize,
    /// Every size it may name, smallest first
    pub sizes: Vec<MachineSize>,
}

impl SizeOffer {
    /// The classes from 1x4 up to `ceiling`, and `granted`, smallest
    /// first, each once.
    #[must_use]
    pub fn up_to(ceiling: MachineSize, granted: &[MachineSize]) -> Self {
        let mut sizes = Vec::new();
        let mut class = Some(MachineSize::S1x4);
        while let Some(size) = class.filter(|size| *size <= ceiling) {
            sizes.push(size);
            class = MachineSize::from_vcpu(size.vcpu() * 2);
        }
        sizes.extend_from_slice(granted);
        sizes.sort_unstable();
        sizes.dedup();
        Self { ceiling, sizes }
    }

    /// The largest size offered.
    #[must_use]
    pub fn largest(&self) -> MachineSize {
        self.sizes.last().copied().unwrap_or(self.ceiling)
    }

    /// Whether `size` may be asked for.
    #[must_use]
    pub fn allows(&self, size: MachineSize) -> bool {
        self.sizes.contains(&size)
    }
}

impl Default for SizeOffer {
    fn default() -> Self {
        Self::up_to(PLATFORM_CEILING, &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_is_the_doubling_ladder_to_the_ceiling_plus_grants() {
        let offer = SizeOffer::up_to(MachineSize::S32x128, &[]);
        let specs: Vec<String> = offer.sizes.iter().map(|s| s.as_spec()).collect();
        assert_eq!(specs, ["1x4", "2x8", "4x16", "8x32", "16x64", "32x128"]);
        assert_eq!(offer.largest(), MachineSize::S32x128);

        let granted = MachineSize::new(12, 96).unwrap();
        let offer = SizeOffer::up_to(MachineSize::S4x16, &[granted, MachineSize::S2x8]);
        assert_eq!(offer.sizes.len(), 4);
        assert_eq!(offer.largest(), granted);
        assert!(!offer.allows(MachineSize::S8x32));
        assert_eq!(SizeOffer::default().largest(), MachineSize::S8x32);
    }
}
