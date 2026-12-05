"""Reference generator for the rule-trace avatars (docs/generative-avatars.md).

Everything an implementation in Rust must reproduce lives here: the key,
the hash, the automaton, the guards, the tier grid, pooling and the size
ladder. `avatar_sheet.py` draws the sample sheets from it, and
`avatar_sheet.py --vectors` prints the grids a Rust test asserts against.

Standard library only, deterministic, no I/O.
"""

from __future__ import annotations

from dataclasses import dataclass

MASK64 = (1 << 64) - 1
FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x100000001B3
GOLDEN = 0x9E3779B97F4A7C15

# Tiers, weakest first. A grid cell holds one of these.
GROUND, DIM, MID, BRIGHT = 0, 1, 2, 3
TIER_CHARS = ".-o#"

# Elementary cellular automaton rules an agent's trace may run. 60 and 90
# are left out: on a ring of 8 cells every trace of theirs dies out; 182
# is too: its traces nearly always crowd past the density guard.
AGENT_RULES = (18, 22, 30, 41, 45, 54, 57, 73, 105, 106, 110, 126, 137, 150, 154, 169)
# Left-right symmetric rules (f(l, c, r) == f(r, c, l)) for the human,
# so a mirrored first row stays mirrored. 90 dies out as above; 126 and
# 182 saturate from a mirrored row, so 146 and 33 stand in for them.
HUMAN_RULES = (18, 22, 33, 54, 73, 105, 146, 150)

SIDE = 8  # cells a side of the full grid
LIT_MIN, LIT_MAX = 14, 40  # lit cells allowed among the 60 unmasked ones
ATTEMPTS = 8
POOLED_LIT_MIN, POOLED_LIT_MAX = 4, 12  # lit cells of the 16 pooled ones
CORNERS = ((0, 0), (0, SIDE - 1), (SIDE - 1, 0), (SIDE - 1, SIDE - 1))
FALLBACK_ROW = 0x18  # the middle pair, for an all-off or all-on first row
FALLBACK_HALF = 0x1  # the human's: the middle pair once mirrored

# Orientation: which way time runs across the tile.
DOWN, UP, RIGHT, LEFT = 0, 1, 2, 3
ORIENT_NAMES = ("down", "up", "right", "left")


def key_of(sender: str) -> str:
    """The hash key: trimmed, a trailing reply arrow dropped, ASCII lowercased."""
    key = sender.strip()
    if key.endswith("\u21a9"):
        key = key[:-1].rstrip()
    return "".join(c.lower() if c.isascii() else c for c in key)


def fnv1a64(data: bytes) -> int:
    h = FNV_OFFSET
    for byte in data:
        h ^= byte
        h = (h * FNV_PRIME) & MASK64
    return h


def mix64(z: int) -> int:
    """SplitMix64's finalizer."""
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
    return z ^ (z >> 31)


class Words:
    """A SplitMix64 stream seeded with `mix64(fnv1a64(key))`."""

    def __init__(self, key: str) -> None:
        self.state = mix64(fnv1a64(key.encode("utf-8")))

    def next(self) -> int:
        self.state = (self.state + GOLDEN) & MASK64
        return mix64(self.state)


def cell(row: int, x: int) -> int:
    """Cell `x` (0 is the left) of an 8-cell row byte, most significant bit left."""
    return (row >> (SIDE - 1 - x)) & 1


def step(rule: int, row: int) -> int:
    out = 0
    for x in range(SIDE):
        left = cell(row, (x - 1) % SIDE)
        here = cell(row, x)
        right = cell(row, (x + 1) % SIDE)
        if (rule >> (left << 2 | here << 1 | right)) & 1:
            out |= 1 << (SIDE - 1 - x)
    return out


def run(rule: int, row0: int) -> list[int]:
    rows = [row0]
    while len(rows) < SIDE:
        rows.append(step(rule, rows[-1]))
    return rows


def trace(rows: list[int]) -> list[list[int]]:
    """Tiers in time order: row t is generation t."""
    grid = []
    for t, row in enumerate(rows):
        line = []
        for x in range(SIDE):
            lit = cell(row, x)
            before = cell(rows[t - 1], x) if t > 0 else 0
            if lit:
                line.append(MID if before else BRIGHT)
            else:
                line.append(DIM if before else GROUND)
        grid.append(line)
    return grid


def orient(ts: list[list[int]], way: int) -> list[list[int]]:
    """`ts[t][x]` laid on the tile with time running `way`."""
    n = SIDE - 1
    pick = {
        DOWN: lambda y, x: ts[y][x],
        UP: lambda y, x: ts[n - y][x],
        RIGHT: lambda y, x: ts[x][y],
        LEFT: lambda y, x: ts[n - x][y],
    }[way]
    return [[pick(y, x) for x in range(SIDE)] for y in range(SIDE)]


def mirror(grid: list[list[int]]) -> list[list[int]]:
    return [list(reversed(line)) for line in grid]


def lit_count(grid: list[list[int]]) -> int:
    return sum(1 for line in grid for tier in line if tier >= MID)


@dataclass(frozen=True)
class Avatar:
    key: str
    human: bool
    attempt: int  # 0-based index of the word kept
    rule: int
    way: int
    row0: int
    grid: tuple[tuple[int, ...], ...]  # 8 x 8 tiers, corners masked

    def pooled(self) -> list[list[int]]:
        return pool(self.grid)


def mirrored_half(half: int) -> int:
    """A 4-bit half (bit 3 is cell 0) mirrored into a symmetric row byte."""
    left = half & 0xF
    right = int(f"{left:04b}"[::-1], 2)
    return left << 4 | right


def candidate(word: int, human: bool) -> tuple[int, int, int]:
    """Rule, orientation and first row picked by one word."""
    if human:
        rule = HUMAN_RULES[word & 7]
        way = (word >> 4) & 1
        half = (word >> 8) & 0xF
        if half in (0x0, 0xF):
            half = FALLBACK_HALF
        return rule, way, mirrored_half(half)
    rule = AGENT_RULES[word & 15]
    way = (word >> 4) & 3
    row0 = (word >> 8) & 0xFF
    if row0 in (0x00, 0xFF):
        row0 = FALLBACK_ROW
    return rule, way, row0


def alive(rows: list[int]) -> bool:
    """Every generation after the first differs from the one before and is
    neither all off nor all on: no still life, no dead or saturated trace."""
    return all(row not in (0x00, 0xFF, rows[t]) for t, row in enumerate(rows[1:]))


def passes(rows: list[int], grid: list[list[int]], human: bool) -> bool:
    """The guards: a live trace, neither sparse nor crowded at 8 x 8 or
    pooled to 4 x 4, and an agent's not its own mirror image at either."""
    if not alive(rows) or not LIT_MIN <= lit_count(grid) <= LIT_MAX:
        return False
    small = pool(grid)
    if not POOLED_LIT_MIN <= lit_count(small) <= POOLED_LIT_MAX:
        return False
    return human or (grid != mirror(grid) and small != mirror(small))


def avatar(sender: str, human: bool) -> Avatar:
    """The avatar of `sender`; `human` marks the signed-in user."""
    key = key_of(sender)
    words = Words(key)
    for attempt in range(ATTEMPTS):
        rule, way, row0 = candidate(words.next(), human)
        rows = run(rule, row0)
        grid = orient(trace(rows), way)
        for y, x in CORNERS:
            grid[y][x] = GROUND
        if passes(rows, grid, human) or attempt == ATTEMPTS - 1:
            frozen = tuple(tuple(line) for line in grid)
            return Avatar(key, human, attempt, rule, way, row0, frozen)
    raise AssertionError("unreachable: the last attempt is always kept")


def pool(grid) -> list[list[int]]:
    """8 x 8 tiers to 4 x 4, a 2 x 2 block to a cell, by how many of its
    cells are lit: three or four give BRIGHT, two MID, one DIM; none lit
    gives DIM when a DIM is among them, else GROUND."""
    out = []
    for j in range(SIDE // 2):
        line = []
        for i in range(SIDE // 2):
            block = [grid[2 * j + dy][2 * i + dx] for dy in (0, 1) for dx in (0, 1)]
            lit = sum(1 for t in block if t >= MID)
            if lit >= 3:
                line.append(BRIGHT)
            elif lit == 2:
                line.append(MID)
            elif lit == 1 or DIM in block:
                line.append(DIM)
            else:
                line.append(GROUND)
        out.append(line)
    return out


def as_text(grid) -> list[str]:
    return ["".join(TIER_CHARS[t] for t in line) for line in grid]


# --- Size ladder -----------------------------------------------------------

RADIUS_SHARE = 0.22  # the app's corner radius against the side
BORDER = 1


@dataclass(frozen=True)
class Layout:
    """How a tile of `side` pixels is drawn."""

    side: int
    kind: str  # "full", "pooled", "bare" or "solid"
    cells: int  # cells a side: 8, 4 or 0
    pitch: int
    bit: int  # lit square's side; pitch minus the gap
    offset: int  # grid's top-left inside the tile, both axes
    border: int  # 1 px faint border, or 0
    radius: int  # outer corner radius
    inner_radius: int  # ground quad's radius, inside the border


def rounded(px: float) -> int:
    """Round half away from zero, as Rust's f32::round does."""
    return int(px + 0.5) if px >= 0 else -int(-px + 0.5)


def layout(side: int) -> Layout:
    radius = rounded(side * RADIUS_SHARE)
    if side >= 28:
        pad = max(2, rounded(side / 18))
        cells, pitch, border = 8, (side - 2 * pad) // 8, BORDER
        kind = "full"
    elif side >= 16:
        cells, pitch, border = 4, (side - 4) // 4, BORDER
        kind = "pooled"
    elif side >= 8:
        cells, pitch, border = 4, side // 4, 0
        kind = "bare"
    else:
        return Layout(side, "solid", 0, 0, 0, 0, 0, radius, radius)
    gap = 0 if kind == "bare" else max(1, rounded(pitch / 4))
    offset = (side - cells * pitch) // 2
    inner = rounded((side - 2 * border) * RADIUS_SHARE) if border else radius
    return Layout(side, kind, cells, pitch, pitch - gap, offset, border, radius, inner)


def tile_grid(av: Avatar, lay: Layout):
    """The grid drawn at `lay`: full, pooled (corners masked when bare), or None."""
    if lay.kind == "full":
        return [list(line) for line in av.grid]
    if lay.kind == "solid":
        return None
    grid = pool(av.grid)
    if lay.kind == "bare":
        for y, x in ((0, 0), (0, 3), (3, 0), (3, 3)):
            grid[y][x] = GROUND
    return grid


def bit_rects(av: Avatar, lay: Layout):
    """(x, y, w, h, tier) for every cell drawn above the ground."""
    grid = tile_grid(av, lay)
    if grid is None:
        return []
    out = []
    for y, line in enumerate(grid):
        for x, tier in enumerate(line):
            if tier != GROUND:
                left = lay.offset + x * lay.pitch
                top = lay.offset + y * lay.pitch
                out.append((left, top, lay.bit, lay.bit, tier))
    return out


def inside_rounded(px: float, py: float, x0: float, x1: float, r: float) -> bool:
    """Whether point (px, py) lies in the square [x0, x1]^2 with corner radius r."""
    if not (x0 <= px <= x1 and x0 <= py <= x1):
        return False
    cx = min(max(px, x0 + r), x1 - r)
    cy = min(max(py, x0 + r), x1 - r)
    return (px - cx) ** 2 + (py - cy) ** 2 <= r * r + 1e-9


def check_geometry(av: Avatar, lay: Layout) -> None:
    """Every pixel of every bit has its centre inside the ground's rounded
    square: quads cannot be clipped, so a bit over a corner would poke out
    of the tile."""
    lo, hi = lay.border, lay.side - lay.border
    for left, top, w, h, _ in bit_rects(av, lay):
        # The rounded square is convex, so a bit's corner pixels stand for it.
        for px in (left, left + w - 1):
            for py in (top, top + h - 1):
                if not inside_rounded(px + 0.5, py + 0.5, lo, hi, lay.inner_radius):
                    raise AssertionError(f"{av.key} at {lay.side}px: pixel {px},{py} pokes out")


def hamming(a, b) -> int:
    return sum(1 for la, lb in zip(a, b) for ta, tb in zip(la, lb) if ta != tb)
