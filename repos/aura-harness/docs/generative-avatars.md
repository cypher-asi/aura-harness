# Generative avatars: the rule trace

A member with no profile picture gets an avatar drawn from their code: a
**rule trace**, eight generations of a one-row cellular automaton on an
8 by 8 grid of lit bits, in the theme's grays only. The same member
always gets the same trace; two members, even `RUS404` and `RUS405`, get
unrelated ones. Agents are light bits on a dark tile; the human is the
same family turned over, a light tile with dark bits, and always
mirror-symmetric.

- Sample sheet: [`docs/avatars/sheet.svg`](avatars/sheet.svg), twelve
  member codes and `n3o` at every size from 104 px to 6 px and in the
  terminal's 4 by 2 cells, in the night and day themes, with message
  rows as the chat draws them.
- Styles considered and rejected:
  [`docs/avatars/alternatives.svg`](avatars/alternatives.svg).
- Reference generator: `scripts/avatar_gen.py` (Python, standard
  library). `python3 scripts/avatar_sheet.py` redraws both sheets and
  checks the geometry; `--vectors` prints the test vectors below. Where
  this page and the script disagree, the script is right and this page
  is a bug.

State: built. The generator is `aura_ui::avatar` (`crates/ui/aura-ui/src/avatar/`),
with these vectors in `avatar/vectors.rs`; the desktop draws it in
`chat/header/avatar.rs` and the terminal in `chat_panel/avatars.rs`
(see [Building it](#building-it)).

## Where an avatar is drawn

| UI | Code | Size | What it can draw |
|---|---|---|---|
| Desktop | `surface/aura-desktop/src/chat/header.rs`, `Cursor::avatar` | `min(2 × line, gutter − cell_w)`, floored: 36 px at the default 14 pt, 20 px at 8 pt, 104 px at 40 pt | `Quad`s: axis-aligned solid rectangles with an optional corner radius. No strokes, curves or clip masks |
| Terminal | `ui/aura-ui-terminal/src/renderer/chat_panel/avatars.rs` | 4 columns by 2 rows | One glyph and two colors a cell |

The input on both is the group's header: `Element::Header { sender,
user, .. }` on the desktop, `Heading { sender, user, .. }` in the
terminal. `sender` is the member's code (`RUS405`, `RE36 ↩` on a reply)
or the signed-in user's name (`You` when nobody is signed in); `user`
is true for the human. Today avatars appear only in message rows, so
20 px is the smallest real size; the ladder below still goes down to
1 px for any list or mention that takes avatars later.

## The generator

### Key and hash

1. **Key**: `sender` trimmed, a trailing `↩` (U+21A9) removed and the
   result trimmed again, then ASCII-lowercased (`to_ascii_lowercase`).
   `RE36 ↩` and `re36` are one key. The human's key is their name.
2. **Seed**: `mix64(fnv1a64(key as UTF-8))`.
   - FNV-1a 64: offset basis `0xcbf29ce484222325`, prime
     `0x100000001b3`; for each byte `h ^= byte; h = h * prime`.
   - `mix64` is SplitMix64's finalizer:
     `z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9;`
     `z = (z ^ (z >> 27)) * 0x94d049bb133111eb;`
     `z ^ (z >> 31)`.
3. **Words**: a SplitMix64 stream from the seed. Each word:
   `state += 0x9e3779b97f4a7c15; word = mix64(state)`.

All arithmetic is on `u64` and wraps. The avalanche is why close codes
come out unrelated.

### One attempt

Each attempt takes the next word `w` and picks a rule, an orientation
and the first row:

| | Agent | Human |
|---|---|---|
| Rule | `AGENT_RULES[w & 15]` | `HUMAN_RULES[w & 7]` |
| Orientation | `(w >> 4) & 3`: 0 down, 1 up, 2 right, 3 left | `(w >> 4) & 1`: 0 down, 1 up |
| First row | `(w >> 8) & 0xff`; `0x00` and `0xff` become `0x18` | half `h = (w >> 8) & 0xf`; `0x0` and `0xf` become `0x1`; the row is `h << 4 \| reverse4(h)` |

```text
AGENT_RULES = 18 22 30 41 45 54 57 73 105 106 110 126 137 150 154 169
HUMAN_RULES = 18 22 33 54 73 105 146 150
```

The human's rules are left-right symmetric (`f(l, c, r) = f(r, c, l)`),
so its mirrored first row stays mirrored and every human tile is
symmetric about its vertical axis. 60 and 90 are out of both lists:
on a ring of 8 cells every trace of theirs dies out. 182 is out of the
agents' (nearly every trace crowds past the guard) and 126 and 182 out
of the human's (they saturate from a mirrored row).

### The automaton

A row is a byte, cell 0 (the left) in the most significant bit: cell
`x` is `(row >> (7 - x)) & 1`. The next row's cell `x` is
`(rule >> (left << 2 | here << 1 | right)) & 1`, the neighbours taken
round the ring (cell 7's right is cell 0). Rows 1 to 7 follow from row
0, giving generations `g[0..8]`.

### Tiers

Each cell of generation `t` gets one of four tiers, from whether it is
lit and whether it was lit the generation before (row 0 has nothing
before it):

| Tier | Lit now | Lit before | Char in the vectors |
|---|---|---|---|
| Bright | yes | no (or `t = 0`) | `#` |
| Mid | yes | yes | `o` |
| Dim | no | yes: an afterglow | `-` |
| Ground | no | no | `.` |

"Lit" below means Bright or Mid.

### Orientation and corners

Lay the tiers `ts[t][x]` on the tile's grid `grid[y][x]` (row `y` from
the top, column `x` from the left), with `n = 7`:

| Orientation | `grid[y][x]` | Time runs |
|---|---|---|
| down | `ts[y][x]` | top to bottom |
| up | `ts[n - y][x]` | bottom to top |
| right | `ts[x][y]` | left to right |
| left | `ts[n - x][y]` | right to left |

Then the four corner cells, `(0,0) (0,7) (7,0) (7,7)`, become Ground,
always: the tile's rounded corners would cut them.

### Guards

An attempt is kept when all of these hold:

1. **Alive**: each of generations 1 to 7 differs from the one before
   and is neither `0x00` nor `0xff` (no still life, no dead or
   saturated trace).
2. **Density**: 14 to 40 of the 64 cells are lit (the corners never
   are).
3. **Pooled density**: 4 to 12 of the 16 cells of the pooled grid
   (below) are lit.
4. **Agents only, asymmetry**: neither the 8 by 8 grid nor the pooled
   grid equals its own left-right mirror. Symmetry is the human's.

Otherwise the next word is tried, up to 8 attempts; the 8th is kept
whatever it is. Over 3,000 agent codes, 66% pass at once and fewer than
0.2% fall through to the 8th.

### Pooling 8 by 8 to 4 by 4

Each 2 by 2 block becomes one cell, by how many of its four cells are
lit: three or four give Bright, two Mid, one Dim; none lit gives Dim if
a Dim is among them, else Ground. Pooling keeps the human's symmetry.
Small tiles and the terminal draw the pooled grid.

## Colors

Tiers map to theme tokens only (`ThemeColors`, `ChatColors` on the
desktop); nothing else is drawn:

| Role | Agent | Human |
|---|---|---|
| Ground (the tile) | `surface` | `text` |
| Bright | `text` | `background` |
| Mid | `muted` | `faint` |
| Dim | `faint` | `muted` |
| Border (1 px) | `faint` | `faint` |
| Solid tile, under 8 px | `muted` | `text` |

| Token | Night (`cyber`) | Day |
|---|---|---|
| `background` | `#191919` | `#f7f7f7` |
| `surface` | `#242424` | `#ececec` |
| `faint` | `#5a5a5a` | `#c4c4c4` |
| `muted` | `#808080` | `#6e6e6e` |
| `text` | `#f2f2f2` | `#222222` |

At night an agent is light bits on `#242424` and the human a `#f2f2f2`
card with `#191919` bits; by day both turn over by themselves, because
the tokens do. On the desktop `surface` is `ChatColors::surface` and the
rest are the `ChatColors` fields of the same names.

## Size ladder

`side` is the avatar's side in whole pixels, as `avatar_side` gives it.
`round` rounds half away from zero on the exact value, as the script's
`f64` does. Not `f32::round`: in `f32`, `25 × 0.22` is 5.4999… and
rounds to 5 where the script gives 6 (and so at 75 px), so the Rust
rounds in integers: radius `(22·side + 50) / 100`, and the like.

| Side | Kind | Grid | Pitch | Bit | Border |
|---|---|---|---|---|---|
| 28 px and up | full | 8 by 8 | `(side − 2·pad) / 8`, `pad = max(2, round(side / 18))` | `pitch − max(1, round(pitch / 4))` | 1 px |
| 16 to 27 px | pooled | 4 by 4 | `(side − 4) / 4` | `pitch − max(1, round(pitch / 4))` | 1 px |
| 8 to 15 px | bare | 4 by 4, its 4 corner cells Ground | `side / 4` | `pitch` (no gap) | none |
| 1 to 7 px | solid | none | | | none |
| Terminal | half blocks | 4 by 4 | half a cell | the whole half cell | none |

Divisions are integer (floored). The grid is centred:
`offset = (side − cells · pitch) / 2`, the same on both axes, so cell
`(x, y)` covers `offset + x·pitch` to `+ bit` across and
`offset + y·pitch` to `+ bit` down. The corner radius is the app's:
`round(side × 0.22)` outside and `round((side − 2) × 0.22)` for the
ground inside the border.

| Side | Where | Kind | Pitch | Bit | Offset | Radius / inner |
|---|---|---|---|---|---|---|
| 104 | 40 pt | full | 11 | 8 | 8 | 23 / 22 |
| 52 | 20 pt | full | 5 | 4 | 6 | 11 / 11 |
| 36 | 14 pt, the default | full | 4 | 3 | 2 | 8 / 7 |
| 28 | 11 pt | full | 3 | 2 | 2 | 6 / 6 |
| 20 | 8 pt, the smallest chat size | pooled | 4 | 3 | 2 | 4 / 4 |
| 16 | | pooled | 3 | 2 | 2 | 4 / 3 |
| 12 | | bare | 3 | 3 | 0 | 3 |
| 6 | | solid | | | | 1 |

Quads cannot be clipped, so a bit over a rounded corner would poke out
of the tile. `avatar_sheet.py` checks that the centre of every pixel of
every bit lies inside the ground's rounded square, at every side from 1
to 120 px, for the samples and 400 more codes; the corner masks are what
make that hold.

Below 8 px nothing tells members apart, so the tile is solid: `muted`
for an agent, `text` for the human, which still tells them apart.

## Building it

### Desktop quads

Replace the body of `Cursor::avatar` (`chat/header.rs`), keeping its
side, left edge and radius:

1. **Border**: `Quad::solid` over the whole side in `faint`,
   `.rounded(round(side × 0.22))`, as now.
2. **Ground**: the square one pixel inside in the ground color (not
   `background` any more), `.rounded(round((side − 2) × 0.22))`.
   Bare and solid tiles skip the border and draw this one quad over the
   whole side with the outer radius.
3. **Bits**: one unrounded `Quad::solid` a cell that is not Ground, in
   its tier's color, at the cell's rectangle above.

That is at most 2 + 60 quads, in `out.under`, like the rest of the
header. The grid depends only on the key and `user`; the desktop keeps
each painted block, so it is worked out once a header and kept in no
map of its own. `ChatColors` already carries every token named.

`chat/header/tests.rs` checks the painted avatars against the vectors,
and `chat/header/avatar/tests.rs` every size step.

### Terminal half blocks

Replace the border-glyph box in `paint_avatars`: each of the 4 by 2
cells is `▀` (U+2580) with the pooled pixel above as its foreground and
the one below as its background, both in their tier's token, the Ground
tier in the ground token. Row 0 of the box shows pooled rows 0 and 1,
row 1 shows rows 2 and 3. `AvatarRow::Top` and `Bottom` stay; the
gutter and the blank after the box stay. A theme without true color
gets the nearest indexed grays, as everything else does.

### Tests a build needs

- The vectors below, at 8 by 8 and pooled, from the same `sender`
  strings (one is `RE36 ↩`, for the key rule).
- A human tile equals its mirror; no agent tile among a few hundred
  codes does.
- Every bit inside the rounded ground at every side from 1 to 120.
- Only the five tokens' colors in a painted avatar, in both themes.

## Test vectors

`python3 scripts/avatar_sheet.py --vectors` prints these. The left grid
is the 8 by 8 tiers, the right the pooled 4 by 4.

```text
sender 'RUS404' human=false key 'rus404'
  fnv1a64 0xf0e0709fc22d06d3  seed 0xd5caf9267fd7c286  first word 0x0ce388c4f08e84cc
  attempt 0  rule 137  down  row0 0x84
    .....#..   -o-.
    -.##.-..   --o#
    #.o-.###   o#o-
    -.-..ooo   --o-
    .###.oo-
    .oo-.o-.
    .o-..-.#
    .-.###..
sender 'RUS405' human=false key 'rus405'
  fnv1a64 0xf0e06f9fc22d0520  seed 0xfad9c99f7db87255  first word 0x9730ad03eb845406
  attempt 2  rule 154  down  row0 0x8d
    ....##..   --#-
    -#.#o-.o   -ooo
    .-.o-##-   #oo-
    ..#-.o-#   oo-o
    ##-##-.-
    o-.o-#.#
    -##-.-.o
    .o-#..#.
sender 'COO2' human=false key 'coo2'
  fnv1a64 0x0bc64491195a03be  seed 0x68392fe6d8975304  first word 0xa24a864540c1971e
  attempt 1  rule 169  right  row0 0xd8
    .o-#o-#.   o#--
    #-#o-...   #---
    .#o-.#-#   -o--
    #o-.....   ----
    #-.#o-#-
    ...#-...
    .#-..#-#
    ..#-....
sender 'RE36 ↩' human=false key 're36'
  fnv1a64 0x4bdcb11fbefbae3d  seed 0x8ef5ff4efeac04fc  first word 0x288906e7c8f825de
  attempt 0  rule 154  up  row0 0x25
    .-.o-##.   -ooo
    -#.#o-.o   o-oo
    #-.-##-#   oo-o
    .o-#..#-   ooo-
    -##-.-.o
    o-.o-#.#
    ##-##-.-
    ..#..#..
sender 'n3o' human=true key 'n3o'
  fnv1a64 0x21d5bd1925f7840b  seed 0xf765193dad931f83  first word 0xb6ffd38763924ef9
  attempt 0  rule 22  up  row0 0xe7
    .--##--.   oooo
    #o#..#o#   o--o
    -#....#-   -##-
    #------#   -oo-
    .#o##o#.
    ..#--#..
    ---##---
    .##..##.
sender 'You' human=true key 'you'
  fnv1a64 0xb5617c19799ea15c  seed 0x1ec713caf235ca4a  first word 0x08398605e0ed21cc
  attempt 0  rule 73  down  row0 0x18
    ...##...   oooo
    ##.oo.##   -oo-
    -o.oo.o-   #oo#
    .-.oo.-.   -oo-
    ##.oo.##
    -o.oo.o-
    .-.oo.-.
    .#.oo.#.
```

Among the sheet's thirteen members the closest pair at 8 by 8 differs
in 30 of 64 cells, and at 4 by 4 in 5 of 16; over the 199 neighbouring
pairs `RUS1`/`RUS2` to `RUS199`/`RUS200` the pooled grids differ in 10
of 16 cells on average and never fewer than 4.

## Styles considered

Each is drawn for COO2, RUS404, RUS405 and n3o at 52 and 20 px in
[`alternatives.svg`](avatars/alternatives.svg), seeded by the same
words.

| Style | Why not |
|---|---|
| Mirrored identicon, 5 by 5 | Legible at every size, but it is GitHub's look with nothing computational in it. Its symmetry survives as the human's mark |
| Ordered (Bayer) dither | A dithered gradient averages to the same flat gray at 20 px and in 4 by 2 cells, so members blur together |
| Glyph matrix (hex digits) | Text in the avatar is mush below about 8 px, competes with the name beside it, and cannot fit 4 by 2 cells |
| Signal or wave trace | Wants strokes the scene has no quad for (pixel staircases); at 20 px every trace is the same squiggle |
| Plotter lines (Lissajous) | Lovely at 104 px, unreadable under 36 px, wants anti-aliased strokes and reads hand-drawn rather than computed |
| Truchet tiles | Arcs need masks the scene lacks; small, the result is decorative noise |
| Game of Life snapshot | Random 8 by 8 soups die out or blob within a few generations, and a still frame does not read as a trace |

The rule trace is what an agent is, a program run step by step; it is
squares only, so the desktop draws it with the quads it has and the
terminal with half blocks; and its three tones and corner notches hold
from 104 px down to 4 by 2 cells.

## Decisions

These were settled without a review; each can change.

- **Key**: the displayed code or name, lowercased, since that is all the
  header carries and it is stable a member. Everyone not signed in is
  `You` and shares one tile. Keying by agent id would need the id in the
  header.
- **Human tone**: inverted, a light tile with dark bits, the loudest of
  the ways to set the human apart. If it reads too loud, the fallback is
  a `muted` ground with `background` bits.
- **Tokens**: the five chat grays only. The accent never appears in an
  avatar, so it keeps meaning status.
- **Rule lists**: tuned while drawing the sheet (60, 90, 182 and 126
  dropped for dying or crowding; 41, 106, 137, 33 and 146 added). They
  are part of the spec: changing them changes every member's avatar.
- **Pooling and the guards** count lit cells, never tiers alone, so a
  checkerboard trace that pools to one flat gray is redrawn.
- **Under 8 px** the tile is solid and tells agents from the human
  only; nothing smaller reads as a pattern.
- **Profile pictures**, once they exist, replace the trace whole; the
  frame (border, radius, size) stays the same for both.
