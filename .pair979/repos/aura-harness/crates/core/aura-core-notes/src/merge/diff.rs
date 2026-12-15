//! A line diff: Myers' O((N+M)D) algorithm over lines, after trimming
//! the lines both ends share. Past [`MAX_EDIT_DISTANCE`] it gives up and
//! calls the whole middle one change, which is still correct, only
//! coarser.

use std::ops::Range;

/// Most differing lines the search follows before it calls the middle
/// one change.
pub const MAX_EDIT_DISTANCE: usize = 2000;

/// Lines `base` of the old text became lines `new` of the new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The old lines replaced (empty for an insertion)
    pub base: Range<usize>,
    /// The new lines put there (empty for a deletion)
    pub new: Range<usize>,
}

/// The hunks turning `old` into `new`, in order.
#[must_use]
pub fn diff_lines(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let pairs = myers(a, b).unwrap_or_default();
    hunks_from_matches(&pairs, a.len(), b.len(), prefix)
}

/// The matched line pairs `(i, j)` of `a` and `b`, in order; `None` past
/// [`MAX_EDIT_DISTANCE`].
fn myers(a: &[&str], b: &[&str]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (a.len(), b.len());
    let max = (n + m).min(MAX_EDIT_DISTANCE);
    let offset = max + 1;
    let mut v = vec![0_usize; 2 * max + 3];
    let mut trace = Trace::default();
    for d in 0..=max {
        trace.keep(&v, offset, d);
        for k in (0..=2 * d).step_by(2) {
            let diag = offset + k - d;
            let mut x = if k == 0 || (k != 2 * d && v[diag - 1] < v[diag + 1]) {
                v[diag + 1]
            } else {
                v[diag - 1] + 1
            };
            let mut y = (x + d).checked_sub(k)?;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[diag] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, a, b, offset));
            }
        }
    }
    None
}

/// The search's furthest points before each round `d`: only the
/// diagonals `-d..=d` can hold one, so only they are kept.
#[derive(Default)]
struct Trace {
    rounds: Vec<Vec<usize>>,
}

impl Trace {
    fn keep(&mut self, v: &[usize], offset: usize, d: usize) {
        self.rounds.push(v[offset - d..=offset + d].to_vec());
    }

    /// Diagonal `k` (stored as `offset + k`) before round `d`.
    fn at(&self, d: usize, offset: usize, k: usize) -> usize {
        self.rounds
            .get(d)
            .and_then(|round| round.get((k + d).checked_sub(offset)?))
            .copied()
            .unwrap_or(0)
    }
}

fn backtrack(trace: &Trace, a: &[&str], b: &[&str], offset: usize) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (a.len(), b.len());
    let mut pairs = Vec::new();
    for d in (0..trace.rounds.len()).rev() {
        // k = x - y, stored at offset + k.
        let k = x + offset - y;
        let v = |k| trace.at(d, offset, k);
        let from_down = d == 0 || k == offset - d || (k != offset + d && v(k - 1) < v(k + 1));
        let prev_k = if from_down { k + 1 } else { k - 1 };
        let (prev_x, prev_y) = if d == 0 {
            (0, 0)
        } else {
            let prev_x = v(prev_k);
            (prev_x, prev_x + offset - prev_k)
        };
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            pairs.push((x, y));
        }
        x = prev_x;
        y = prev_y;
    }
    pairs.reverse();
    pairs
}

fn hunks_from_matches(pairs: &[(usize, usize)], n: usize, m: usize, shift: usize) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    for &(pi, pj) in pairs.iter().chain(std::iter::once(&(n, m))) {
        if pi > i || pj > j {
            hunks.push(Hunk {
                base: shift + i..shift + pi,
                new: shift + j..shift + pj,
            });
        }
        i = pi + 1;
        j = pj + 1;
    }
    hunks
}
