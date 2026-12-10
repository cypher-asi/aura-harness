//! The test vectors of `docs/generative-avatars.md`, as
//! `python3 scripts/avatar_sheet.py --vectors` prints them: what the
//! generator must give for six senders, for this crate's tests and the
//! front ends' (the desktop's quads, the terminal's half blocks).

use super::{Avatar, Grid, PooledGrid, Tier};

/// One sender's expected trace.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Vector {
    /// The header's text, as the front ends pass it
    pub sender: &'static str,
    pub human: bool,
    pub key: &'static str,
    pub fnv1a64: u64,
    pub seed: u64,
    pub first_word: u64,
    /// 0-based index of the word kept
    pub attempt: usize,
    pub rule: u8,
    /// `down`, `up`, `right` or `left`
    pub way: &'static str,
    pub row0: u8,
    /// The 8 by 8 tiers in `.-o#`, rows from the top
    pub grid: [&'static str; 8],
    /// The pooled 4 by 4
    pub pooled: [&'static str; 4],
}

impl Vector {
    /// The avatar the vector is of.
    #[must_use]
    pub fn avatar(&self) -> Avatar {
        Avatar::of(self.sender, self.human)
    }

    /// The expected 8 by 8 tiers.
    #[must_use]
    pub fn tiers(&self) -> Grid {
        parse(&self.grid)
    }

    /// The expected pooled tiers.
    #[must_use]
    pub fn pooled_tiers(&self) -> PooledGrid {
        parse(&self.pooled)
    }

    /// The vector of `sender`, when the doc lists one.
    #[must_use]
    pub fn of(sender: &str) -> Option<Self> {
        VECTORS.into_iter().find(|vector| vector.sender == sender)
    }
}

/// `rows` of `.-o#` as tiers; anything else is Ground.
fn parse<const N: usize>(rows: &[&str; N]) -> [[Tier; N]; N] {
    let mut grid = [[Tier::Ground; N]; N];
    for (line, row) in grid.iter_mut().zip(rows) {
        for (tier, symbol) in line.iter_mut().zip(row.chars()) {
            *tier = Tier::from_symbol(symbol).unwrap_or(Tier::Ground);
        }
    }
    grid
}

/// The doc's six vectors: four agents (one a reply, `RE36 ↩`, for the key
/// rule; two kept on a later word) and two humans.
pub const VECTORS: [Vector; 6] = [
    Vector {
        sender: "RUS404",
        human: false,
        key: "rus404",
        fnv1a64: 0xf0e0_709f_c22d_06d3,
        seed: 0xd5ca_f926_7fd7_c286,
        first_word: 0x0ce3_88c4_f08e_84cc,
        attempt: 0,
        rule: 137,
        way: "down",
        row0: 0x84,
        grid: [
            ".....#..", "-.##.-..", "#.o-.###", "-.-..ooo", ".###.oo-", ".oo-.o-.", ".o-..-.#",
            ".-.###..",
        ],
        pooled: ["-o-.", "--o#", "o#o-", "--o-"],
    },
    Vector {
        sender: "RUS405",
        human: false,
        key: "rus405",
        fnv1a64: 0xf0e0_6f9f_c22d_0520,
        seed: 0xfad9_c99f_7db8_7255,
        first_word: 0x9730_ad03_eb84_5406,
        attempt: 2,
        rule: 154,
        way: "down",
        row0: 0x8d,
        grid: [
            "....##..", "-#.#o-.o", ".-.o-##-", "..#-.o-#", "##-##-.-", "o-.o-#.#", "-##-.-.o",
            ".o-#..#.",
        ],
        pooled: ["--#-", "-ooo", "#oo-", "oo-o"],
    },
    Vector {
        sender: "COO2",
        human: false,
        key: "coo2",
        fnv1a64: 0x0bc6_4491_195a_03be,
        seed: 0x6839_2fe6_d897_5304,
        first_word: 0xa24a_8645_40c1_971e,
        attempt: 1,
        rule: 169,
        way: "right",
        row0: 0xd8,
        grid: [
            ".o-#o-#.", "#-#o-...", ".#o-.#-#", "#o-.....", "#-.#o-#-", "...#-...", ".#-..#-#",
            "..#-....",
        ],
        pooled: ["o#--", "#---", "-o--", "----"],
    },
    Vector {
        sender: "RE36 \u{21a9}",
        human: false,
        key: "re36",
        fnv1a64: 0x4bdc_b11f_befb_ae3d,
        seed: 0x8ef5_ff4e_feac_04fc,
        first_word: 0x2889_06e7_c8f8_25de,
        attempt: 0,
        rule: 154,
        way: "up",
        row0: 0x25,
        grid: [
            ".-.o-##.", "-#.#o-.o", "#-.-##-#", ".o-#..#-", "-##-.-.o", "o-.o-#.#", "##-##-.-",
            "..#..#..",
        ],
        pooled: ["-ooo", "o-oo", "oo-o", "ooo-"],
    },
    Vector {
        sender: "n3o",
        human: true,
        key: "n3o",
        fnv1a64: 0x21d5_bd19_25f7_840b,
        seed: 0xf765_193d_ad93_1f83,
        first_word: 0xb6ff_d387_6392_4ef9,
        attempt: 0,
        rule: 22,
        way: "up",
        row0: 0xe7,
        grid: [
            ".--##--.", "#o#..#o#", "-#....#-", "#------#", ".#o##o#.", "..#--#..", "---##---",
            ".##..##.",
        ],
        pooled: ["oooo", "o--o", "-##-", "-oo-"],
    },
    Vector {
        sender: "You",
        human: true,
        key: "you",
        fnv1a64: 0xb561_7c19_799e_a15c,
        seed: 0x1ec7_13ca_f235_ca4a,
        first_word: 0x0839_8605_e0ed_21cc,
        attempt: 0,
        rule: 73,
        way: "down",
        row0: 0x18,
        grid: [
            "...##...", "##.oo.##", "-o.oo.o-", ".-.oo.-.", "##.oo.##", "-o.oo.o-", ".-.oo.-.",
            ".#.oo.#.",
        ],
        pooled: ["oooo", "-oo-", "#oo#", "-oo-"],
    },
];
