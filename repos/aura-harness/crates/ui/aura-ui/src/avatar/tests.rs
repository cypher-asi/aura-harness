use super::trace::{
    alive, fnv1a64, key_of, lit_count, mirror, mix64, orient, passes, pool, run, tiers, trace, Way,
    Words,
};
use super::vectors::{Vector, VECTORS};
use super::*;

/// `grid` as the doc's rows of `.-o#`.
fn text<const N: usize>(grid: &[[Tier; N]; N]) -> Vec<String> {
    (grid.iter())
        .map(|line| line.iter().map(|tier| tier.symbol()).collect())
        .collect()
}

/// The agent codes the guards and geometry are checked over.
fn agent_codes() -> Vec<String> {
    ["RUS", "ENG", "CO"]
        .iter()
        .flat_map(|prefix| (0..100).map(move |n| format!("{prefix}{n}")))
        .collect()
}

/// The humans' names checked: the doc's two and a hundred more.
fn human_names() -> Vec<String> {
    let mut names = vec!["n3o".to_string(), "You".to_string()];
    names.extend((0..100).map(|n| format!("user{n}")));
    names
}

/// Every avatar the guards and geometry are checked over.
fn population() -> Vec<Avatar> {
    let agents = agent_codes()
        .into_iter()
        .map(|code| Avatar::of(&code, false));
    let humans = human_names()
        .into_iter()
        .map(|name| Avatar::of(&name, true));
    let doc = VECTORS.iter().map(Vector::avatar);
    doc.chain(agents).chain(humans).collect()
}

#[test]
fn the_generator_gives_the_docs_test_vectors() {
    for vector in VECTORS {
        let sender = vector.sender;
        let key = key_of(sender);
        assert_eq!(key, vector.key, "{sender}");
        assert_eq!(fnv1a64(key.as_bytes()), vector.fnv1a64, "{sender}");
        assert_eq!(mix64(vector.fnv1a64), vector.seed, "{sender}");
        assert_eq!(Words::new(&key).word(), vector.first_word, "{sender}");
        let kept = trace(sender, vector.human);
        let picked = (kept.attempt, kept.rule, kept.way.name(), kept.row0);
        let want = (vector.attempt, vector.rule, vector.way, vector.row0);
        assert_eq!(picked, want, "{sender}");
        let avatar = vector.avatar();
        assert_eq!(text(avatar.grid()), vector.grid, "{sender} at 8 by 8");
        assert_eq!(text(&avatar.pooled()), vector.pooled, "{sender} pooled");
        assert_eq!(*avatar.grid(), vector.tiers(), "{sender}");
        assert_eq!(avatar.pooled(), vector.pooled_tiers(), "{sender}");
        assert_eq!(avatar.is_human(), vector.human);
    }
}

#[test]
fn the_key_is_the_trimmed_lowercased_name_without_a_reply_arrow() {
    let cases = [
        ("RUS404", "rus404"),
        ("  RE36 \u{21a9} ", "re36"),
        ("re36\u{21a9}", "re36"),
        ("Zoë", "zoë"),
        ("ÉCOLE", "École"),
    ];
    for (sender, want) in cases {
        assert_eq!(key_of(sender), want, "{sender:?}");
    }
    assert_eq!(
        Avatar::of("RE36 \u{21a9}", false),
        Avatar::of("re36", false)
    );
    assert_ne!(Avatar::of("RUS404", false), Avatar::of("RUS405", false));
}

#[test]
fn every_size_step_lays_out_as_the_docs_table() {
    // side, kind, pitch, bit, offset, radius, inner radius
    let table = [
        (104, Kind::Full, 11, 8, 8, 23, 22),
        (52, Kind::Full, 5, 4, 6, 11, 11),
        (36, Kind::Full, 4, 3, 2, 8, 7),
        (28, Kind::Full, 3, 2, 2, 6, 6),
        (20, Kind::Pooled, 4, 3, 2, 4, 4),
        (16, Kind::Pooled, 3, 2, 2, 4, 3),
        (12, Kind::Bare, 3, 3, 0, 3, 3),
        (6, Kind::Solid, 0, 0, 0, 1, 1),
    ];
    for (side, kind, pitch, bit, offset, radius, inner) in table {
        let layout = Layout::of(side);
        let got = (
            layout.kind,
            layout.pitch,
            layout.bit,
            layout.offset,
            layout.radius,
            layout.inner_radius,
        );
        assert_eq!(got, (kind, pitch, bit, offset, radius, inner), "{side} px");
        let border = u32::from(matches!(kind, Kind::Full | Kind::Pooled));
        assert_eq!(layout.border, border, "{side} px");
    }
    // Where `f32` rounding would fall a pixel short of the script's.
    assert_eq!(Layout::of(25).radius, 6);
    assert_eq!(Layout::of(75).radius, 17);
    // The kind's edges.
    let kinds = [
        (27, Kind::Pooled),
        (15, Kind::Bare),
        (8, Kind::Bare),
        (7, Kind::Solid),
    ];
    for (side, kind) in kinds {
        assert_eq!(Layout::of(side).kind, kind, "{side} px");
    }
}

/// The tiers the bits of `avatar` at `layout` paint, Ground where none.
fn painted(avatar: &Avatar, layout: &Layout) -> Vec<Vec<Tier>> {
    let cells = layout.cells as usize;
    let mut grid = vec![vec![Tier::Ground; cells]; cells];
    for bit in avatar.bits(layout) {
        assert_eq!(bit.side, layout.bit);
        assert_eq!((bit.x - layout.offset) % layout.pitch, 0);
        let x = ((bit.x - layout.offset) / layout.pitch) as usize;
        let y = ((bit.y - layout.offset) / layout.pitch) as usize;
        grid[y][x] = bit.tier;
    }
    grid
}

#[test]
fn the_bits_draw_the_full_grid_the_pooled_one_or_nothing_by_size() {
    for vector in VECTORS {
        let avatar = vector.avatar();
        let full = vector.tiers().map(|line| line.to_vec()).to_vec();
        let pooled = vector.pooled_tiers().map(|line| line.to_vec()).to_vec();
        assert_eq!(painted(&avatar, &Layout::of(36)), full, "{}", vector.sender);
        assert_eq!(
            painted(&avatar, &Layout::of(20)),
            pooled,
            "{}",
            vector.sender
        );
        let mut bare = pooled.clone();
        for (y, x) in [(0, 0), (0, 3), (3, 0), (3, 3)] {
            bare[y][x] = Tier::Ground;
        }
        assert_eq!(painted(&avatar, &Layout::of(12)), bare, "{}", vector.sender);
        assert!(avatar.bits(&Layout::of(6)).is_empty(), "solid under 8 px");
    }
}

#[test]
fn agents_are_dark_tiles_and_the_human_the_same_turned_over() {
    let agent = Avatar::of("RUS404", false);
    let human = Avatar::of("n3o", true);
    let shades = |avatar: &Avatar| {
        (
            avatar.ground(),
            avatar.shade(Tier::Bright),
            avatar.shade(Tier::Mid),
            avatar.shade(Tier::Dim),
            avatar.shade(Tier::Ground),
            avatar.solid(),
        )
    };
    use Shade::{Background, Faint, Muted, Surface, Text};
    assert_eq!(
        shades(&agent),
        (Surface, Text, Muted, Faint, Surface, Muted)
    );
    assert_eq!(shades(&human), (Text, Background, Faint, Muted, Text, Text));
    assert_eq!(BORDER, Faint);
    // The same sender as the human is a different tile.
    assert_ne!(Avatar::of("n3o", false).grid(), human.grid());
}

#[test]
fn every_human_tile_is_its_own_mirror_and_no_agents_is() {
    for name in human_names() {
        let avatar = Avatar::of(&name, true);
        assert_eq!(mirror(avatar.grid()), *avatar.grid(), "{name}");
        assert_eq!(mirror(&avatar.pooled()), avatar.pooled(), "{name} pooled");
    }
    for code in agent_codes() {
        let avatar = Avatar::of(&code, false);
        assert_ne!(mirror(avatar.grid()), *avatar.grid(), "{code}");
    }
}

#[test]
fn every_trace_passes_the_guards_or_is_the_last_word() {
    let senders = (agent_codes().into_iter().map(|code| (code, false)))
        .chain(human_names().into_iter().map(|name| (name, true)));
    for (sender, human) in senders {
        let kept = trace(&sender, human);
        let rows = run(kept.rule, kept.row0);
        assert!(
            passes(&rows, &kept.grid, human) || kept.attempt == 7,
            "{sender}: attempt {}",
            kept.attempt
        );
        assert!(kept.attempt < 8);
        let n = SIDE - 1;
        for (y, x) in [(0, 0), (0, n), (n, 0), (n, n)] {
            assert_eq!(kept.grid[y][x], Tier::Ground, "{sender}'s corners");
        }
    }
}

#[test]
fn the_guards_turn_away_dead_crowded_sparse_and_symmetric_agent_traces() {
    let live = run(137, 0x84);
    assert!(alive(&live));
    let mut dead = live;
    dead[3] = 0x00;
    let mut saturated = live;
    saturated[5] = 0xff;
    let mut still = live;
    still[6] = still[5];
    for rows in [dead, saturated, still] {
        assert!(!alive(&rows), "{rows:x?}");
        assert!(!passes(&rows, &orient(&tiers(&rows), Way::Down), true));
    }
    let n = SIDE - 1;
    let corners = |y: usize, x: usize| (y == 0 || y == n) && (x == 0 || x == n);
    let fill = |lit: &dyn Fn(usize, usize) -> bool| -> Grid {
        let mut grid = [[Tier::Ground; SIDE]; SIDE];
        for (y, line) in grid.iter_mut().enumerate() {
            for (x, tier) in line.iter_mut().enumerate() {
                if lit(y, x) && !corners(y, x) {
                    *tier = Tier::Bright;
                }
            }
        }
        grid
    };
    let sparse = fill(&|y, x| y == 2 && x < 5);
    let crowded = fill(&|_, _| true);
    // 30 lit, within bounds at 8 by 8, but it pools to 14 lit cells.
    let checkerboard = fill(&|y, x| (x + y) % 2 == 0);
    assert_eq!(lit_count(&checkerboard), 30);
    assert_eq!(lit_count(&pool(&checkerboard)), 14);
    for grid in [sparse, crowded, checkerboard] {
        assert!(!passes(&live, &grid, true), "{:?}", text(&grid));
    }
    // A symmetric grid is the human's: an agent's is redrawn.
    let n3o = Vector::of("n3o").expect("the doc's human");
    let (rows, grid) = (run(n3o.rule, n3o.row0), n3o.tiers());
    assert!(passes(&rows, &grid, true));
    assert!(!passes(&rows, &grid, false));
    let rus404 = Vector::of("RUS404").expect("the doc's agent");
    assert!(passes(&live, &rus404.tiers(), false));
}

/// Whether point `(px, py)` lies in the square `[lo, hi]²` with corner
/// radius `r`.
fn inside_rounded(px: f64, py: f64, (lo, hi): (f64, f64), r: f64) -> bool {
    if !(lo..=hi).contains(&px) || !(lo..=hi).contains(&py) {
        return false;
    }
    let cx = px.clamp(lo + r, hi - r);
    let cy = py.clamp(lo + r, hi - r);
    (px - cx).powi(2) + (py - cy).powi(2) <= r * r + 1e-9
}

#[test]
fn every_bit_lies_inside_the_rounded_ground_at_every_side_to_120() {
    for avatar in population() {
        for side in 1..=120 {
            let layout = Layout::of(side);
            let lo = f64::from(layout.border);
            let hi = f64::from(side - layout.border);
            let r = f64::from(layout.inner_radius);
            for bit in avatar.bits(&layout) {
                assert!(bit.x + bit.side <= side && bit.y + bit.side <= side);
                // The rounded square is convex: a bit's corner pixels
                // stand for it.
                for px in [bit.x, bit.x + bit.side - 1] {
                    for py in [bit.y, bit.y + bit.side - 1] {
                        let centre = (f64::from(px) + 0.5, f64::from(py) + 0.5);
                        assert!(
                            inside_rounded(centre.0, centre.1, (lo, hi), r),
                            "{:?} at {side} px: pixel {px},{py}",
                            text(avatar.grid())
                        );
                    }
                }
            }
        }
    }
}
