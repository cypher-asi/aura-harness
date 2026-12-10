//! The generator: key, hash, word stream, the automaton and its guards,
//! and pooling (`docs/generative-avatars.md`, **The generator**). All
//! arithmetic wraps, as the reference script's masks do.

use super::{Grid, PooledGrid, Tier, POOLED, SIDE};
use std::ops::RangeInclusive;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// Elementary rules an agent's trace may run. Part of the spec: changing
/// them changes every member's avatar.
const AGENT_RULES: [u8; 16] = [
    18, 22, 30, 41, 45, 54, 57, 73, 105, 106, 110, 126, 137, 150, 154, 169,
];
/// Left-right symmetric rules for the human, so a mirrored first row
/// stays mirrored.
const HUMAN_RULES: [u8; 8] = [18, 22, 33, 54, 73, 105, 146, 150];

/// Words tried before the last is kept whatever it is.
const ATTEMPTS: usize = 8;
/// Lit cells allowed of the full grid's 64.
const LIT: RangeInclusive<usize> = 14..=40;
/// Lit cells allowed of the pooled grid's 16.
const POOLED_LIT: RangeInclusive<usize> = 4..=12;
/// An agent's first row when the word gives all off or all on.
const FALLBACK_ROW: u8 = 0x18;
/// The human's half row then: the middle pair once mirrored.
const FALLBACK_HALF: u8 = 0x1;

/// Which way time runs across the tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Way {
    Down,
    Up,
    Right,
    Left,
}

impl Way {
    /// The orientation numbered `n` (0 to 3) in the doc.
    const fn from_bits(n: u8) -> Self {
        match n & 3 {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::Right,
            _ => Self::Left,
        }
    }

    /// Its name in the test vectors.
    #[cfg(test)]
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::Right => "right",
            Self::Left => "left",
        }
    }
}

/// The trace kept for a sender, with how it was picked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Trace {
    /// 0-based index of the word kept
    pub(crate) attempt: usize,
    pub(crate) rule: u8,
    pub(crate) way: Way,
    pub(crate) row0: u8,
    /// 8 by 8 tiers, corners masked
    pub(crate) grid: Grid,
}

/// The hash key: trimmed, a trailing reply arrow dropped, ASCII
/// lowercased. `RE36 ↩` and `re36` are one key.
pub(crate) fn key_of(sender: &str) -> String {
    let key = sender.trim();
    let key = key.strip_suffix('\u{21a9}').map_or(key, str::trim_end);
    key.to_ascii_lowercase()
}

/// FNV-1a, 64 bits.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    })
}

/// SplitMix64's finalizer.
pub(crate) const fn mix64(z: u64) -> u64 {
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A SplitMix64 stream seeded with `mix64(fnv1a64(key))`.
pub(crate) struct Words {
    state: u64,
}

impl Words {
    pub(crate) fn new(key: &str) -> Self {
        Self {
            state: mix64(fnv1a64(key.as_bytes())),
        }
    }

    /// The stream's next word.
    pub(crate) const fn word(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GOLDEN);
        mix64(self.state)
    }
}

/// Bits `shift..shift + 8` of `word`, under `mask`.
const fn field(word: u64, shift: u32, mask: u8) -> u8 {
    (word >> shift).to_le_bytes()[0] & mask
}

/// Rule, orientation and first row picked by one word.
fn candidate(word: u64, human: bool) -> (u8, Way, u8) {
    if human {
        // Masked to 0..8, inside the 8 rules.
        let rule = HUMAN_RULES[usize::from(field(word, 0, 7))];
        let way = Way::from_bits(field(word, 4, 1));
        let half = match field(word, 8, 0xf) {
            0x0 | 0xf => FALLBACK_HALF,
            half => half,
        };
        return (rule, way, mirrored_half(half));
    }
    // Masked to 0..16, inside the 16 rules.
    let rule = AGENT_RULES[usize::from(field(word, 0, 15))];
    let way = Way::from_bits(field(word, 4, 3));
    let row0 = match field(word, 8, 0xff) {
        0x00 | 0xff => FALLBACK_ROW,
        row => row,
    };
    (rule, way, row0)
}

/// A 4-bit half (bit 3 is cell 0) mirrored into a symmetric row byte.
const fn mirrored_half(half: u8) -> u8 {
    let left = half & 0xf;
    let right = left.reverse_bits() >> 4;
    left << 4 | right
}

/// Cell `x` (0 is the left) of a row byte, most significant bit left.
const fn cell(row: u8, x: usize) -> bool {
    (row >> (SIDE - 1 - x)) & 1 == 1
}

/// The generation after `row` under `rule`, neighbours taken round the
/// ring.
fn step(rule: u8, row: u8) -> u8 {
    (0..SIDE).fold(0, |out, x| {
        let left = u8::from(cell(row, (x + SIDE - 1) % SIDE));
        let here = u8::from(cell(row, x));
        let right = u8::from(cell(row, (x + 1) % SIDE));
        let lit = (rule >> (left << 2 | here << 1 | right)) & 1;
        out | lit << (SIDE - 1 - x)
    })
}

/// Generations 0 to 7 from `row0`.
pub(super) fn run(rule: u8, row0: u8) -> [u8; SIDE] {
    let mut rows = [row0; SIDE];
    for t in 1..SIDE {
        rows[t] = step(rule, rows[t - 1]);
    }
    rows
}

/// Tiers in time order: row `t` is generation `t`.
pub(super) fn tiers(rows: &[u8; SIDE]) -> Grid {
    let mut grid = [[Tier::Ground; SIDE]; SIDE];
    for (t, line) in grid.iter_mut().enumerate() {
        let before = t.checked_sub(1).map_or(0, |b| rows[b]);
        for (x, tier) in line.iter_mut().enumerate() {
            *tier = match (cell(rows[t], x), cell(before, x)) {
                (true, false) => Tier::Bright,
                (true, true) => Tier::Mid,
                (false, true) => Tier::Dim,
                (false, false) => Tier::Ground,
            };
        }
    }
    grid
}

/// `ts[t][x]` laid on the tile with time running `way`, its four corner
/// cells Ground (the tile's rounded corners would cut them).
pub(super) fn orient(ts: &Grid, way: Way) -> Grid {
    let n = SIDE - 1;
    let mut grid = [[Tier::Ground; SIDE]; SIDE];
    for (y, line) in grid.iter_mut().enumerate() {
        for (x, tier) in line.iter_mut().enumerate() {
            *tier = match way {
                Way::Down => ts[y][x],
                Way::Up => ts[n - y][x],
                Way::Right => ts[x][y],
                Way::Left => ts[n - x][y],
            };
        }
    }
    for (y, x) in [(0, 0), (0, n), (n, 0), (n, n)] {
        grid[y][x] = Tier::Ground;
    }
    grid
}

/// `grid` turned left for right.
pub(crate) fn mirror<const N: usize>(grid: &[[Tier; N]; N]) -> [[Tier; N]; N] {
    let mut out = *grid;
    for line in &mut out {
        line.reverse();
    }
    out
}

/// Lit cells of `grid`.
pub(crate) fn lit_count<const N: usize>(grid: &[[Tier; N]; N]) -> usize {
    grid.iter().flatten().filter(|tier| tier.is_lit()).count()
}

/// 8 by 8 to 4 by 4, a 2 by 2 block to a cell, by how many of it are
/// lit: three or four Bright, two Mid, one Dim; none lit is Dim when a
/// Dim is among them, else Ground.
pub(crate) fn pool(grid: &Grid) -> PooledGrid {
    let mut out = [[Tier::Ground; POOLED]; POOLED];
    for (j, line) in out.iter_mut().enumerate() {
        for (i, tier) in line.iter_mut().enumerate() {
            let block = [
                grid[2 * j][2 * i],
                grid[2 * j][2 * i + 1],
                grid[2 * j + 1][2 * i],
                grid[2 * j + 1][2 * i + 1],
            ];
            let lit = block.iter().filter(|tier| tier.is_lit()).count();
            *tier = match lit {
                3.. => Tier::Bright,
                2 => Tier::Mid,
                1 => Tier::Dim,
                _ if block.contains(&Tier::Dim) => Tier::Dim,
                _ => Tier::Ground,
            };
        }
    }
    out
}

/// Every generation after the first differs from the one before and is
/// neither all off nor all on.
pub(crate) fn alive(rows: &[u8; SIDE]) -> bool {
    rows.windows(2)
        .all(|pair| !matches!(pair, [before, now] if *now == 0x00 || *now == 0xff || now == before))
}

/// The guards: a live trace, neither sparse nor crowded at 8 by 8 or
/// pooled, and an agent's not its own mirror image at either.
pub(crate) fn passes(rows: &[u8; SIDE], grid: &Grid, human: bool) -> bool {
    if !alive(rows) || !LIT.contains(&lit_count(grid)) {
        return false;
    }
    let small = pool(grid);
    if !POOLED_LIT.contains(&lit_count(&small)) {
        return false;
    }
    human || (*grid != mirror(grid) && small != mirror(&small))
}

/// The trace of `sender`: the first of up to 8 words whose trace passes
/// the guards, else the 8th.
pub(crate) fn trace(sender: &str, human: bool) -> Trace {
    let mut words = Words::new(&key_of(sender));
    let mut attempt = 0;
    loop {
        let (rule, way, row0) = candidate(words.word(), human);
        let rows = run(rule, row0);
        let grid = orient(&tiers(&rows), way);
        if attempt + 1 >= ATTEMPTS || passes(&rows, &grid, human) {
            return Trace {
                attempt,
                rule,
                way,
                row0,
                grid,
            };
        }
        attempt += 1;
    }
}
