use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A boxd machine size: vCPUs and memory. boxd's own classes double
/// from 1 vCPU / 4 GiB; which of them an org may use is boxd's answer at
/// runtime (its quota ceiling), not this type's. An operator may also
/// grant an org other shapes ([`Self::new`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MachineSize {
    vcpu: u32,
    memory_gib: u32,
}

impl Default for MachineSize {
    fn default() -> Self {
        Self::S4x16
    }
}

/// Largest vCPU count a size class is parsed with.
const MAX_CLASS_VCPU: u32 = 256;

// The classes keep the names they had as enum variants (`S4x16`), read as
// boxd writes them, so every call site stays as it was.
#[allow(non_upper_case_globals)]
impl MachineSize {
    /// 1 vCPU, 4 GiB.
    pub const S1x4: Self = Self::class(1);
    /// 2 vCPU, 8 GiB (boxd's own default).
    pub const S2x8: Self = Self::class(2);
    /// 4 vCPU, 16 GiB: four parallel Rust compile jobs fit without swap.
    pub const S4x16: Self = Self::class(4);
    /// 8 vCPU, 32 GiB.
    pub const S8x32: Self = Self::class(8);
    /// 16 vCPU, 64 GiB, where the org quota allows it.
    pub const S16x64: Self = Self::class(16);
    /// 32 vCPU, 128 GiB, where the org quota allows it.
    pub const S32x128: Self = Self::class(32);

    /// The sizes every org is offered up to its ceiling, smallest first.
    pub const ALL: [Self; 4] = [Self::S1x4, Self::S2x8, Self::S4x16, Self::S8x32];

    /// The class with `vcpu` vCPUs and 4 GiB each.
    const fn class(vcpu: u32) -> Self {
        Self {
            vcpu,
            memory_gib: vcpu * 4,
        }
    }

    /// A size of `vcpu` vCPUs and `memory_gib` GiB, as boxd names one it
    /// granted; `None` for zero of either.
    #[must_use]
    pub const fn new(vcpu: u32, memory_gib: u32) -> Option<Self> {
        if vcpu == 0 || memory_gib == 0 {
            None
        } else {
            Some(Self { vcpu, memory_gib })
        }
    }

    /// vCPUs of the size.
    #[must_use]
    pub const fn vcpu(self) -> u32 {
        self.vcpu
    }

    /// Memory of the size, in GiB.
    #[must_use]
    pub const fn memory_gib(self) -> u32 {
        self.memory_gib
    }

    /// Memory of the size, in bytes.
    #[must_use]
    pub const fn memory_bytes(self) -> u64 {
        self.memory_gib as u64 * 1024 * 1024 * 1024
    }

    /// The size as boxd's machine specs name it (`"4x16"`).
    #[must_use]
    pub fn as_spec(self) -> String {
        format!("{}x{}", self.vcpu, self.memory_gib)
    }

    /// The next class down, for falling back when a quota refuses this
    /// one; `None` at the smallest.
    #[must_use]
    pub fn smaller(self) -> Option<Self> {
        let below = self.vcpu.checked_next_power_of_two()? / 2;
        let below = if below == self.vcpu { below / 2 } else { below };
        (below >= 1).then(|| Self::class(below))
    }

    /// The class with `vcpu` vCPUs (a power of two), if it is one.
    #[must_use]
    pub fn from_vcpu(vcpu: u32) -> Option<Self> {
        (vcpu.is_power_of_two() && vcpu <= MAX_CLASS_VCPU).then(|| Self::class(vcpu))
    }

    /// The size whose vCPUs and memory a machine reports, if they make
    /// one.
    #[must_use]
    pub fn from_parts(vcpu: u32, memory_bytes: u64) -> Option<Self> {
        let gib = u32::try_from(memory_bytes / (1024 * 1024 * 1024)).ok()?;
        Self::new(vcpu, gib)
    }
}

impl fmt::Display for MachineSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_spec())
    }
}

/// Failure to parse a [`MachineSize`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown machine size `{0}`: expected a size class like 4x16, 8x32 or 16x64")]
pub struct MachineSizeError(pub String);

impl FromStr for MachineSize {
    type Err = MachineSizeError;

    /// Accepts `4x16`, `4x16G`, `4x16GiB` and a bare vCPU count (`4`),
    /// case-insensitively.
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let lower = raw.trim().to_ascii_lowercase();
        let err = || MachineSizeError(raw.trim().to_string());
        let (vcpu, memory) = match lower.split_once('x') {
            Some((vcpu, memory)) => (vcpu, Some(memory)),
            None => (lower.as_str(), None),
        };
        let size = vcpu
            .trim()
            .parse::<u32>()
            .ok()
            .and_then(Self::from_vcpu)
            .ok_or_else(err)?;
        if let Some(memory) = memory {
            let digits = memory
                .trim()
                .trim_end_matches("gib")
                .trim_end_matches("gb")
                .trim_end_matches('g');
            let gib = digits.parse::<u32>().map_err(|_| err())?;
            if gib != size.memory_gib() {
                return Err(err());
            }
        }
        Ok(size)
    }
}

impl Serialize for MachineSize {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.as_spec())
    }
}

impl<'de> Deserialize<'de> for MachineSize {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}
