---
name: Rule-trace generative avatars
overview: 'Design a deterministic, grays-only generative avatar style ("rule trace": a tiny 1D cellular automaton run seeded by the member''s code) for chat message rows, specify it precisely in the design docs, and render a sample sheet plus the rejected alternatives with a reference script.'
created_at: 2026-12-05T00:40:16Z
author: 030d0ee3741c1d3033f0018c2bb89656237496cd4fe88ca92f537a82fc1d9e57
model: claude/claude-opus-5-5
machine: aura-ude1-030d
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: script
  content: 'Write scripts/avatar_sheet.py: generator, guards, pooling, size ladder, corner asserts, vectors'
  status: pending
- id: render
  content: Render docs/avatars/sheet.svg and alternatives.svg; check distinctness in ASCII and tune
  status: pending
- id: doc
  content: Write docs/generative-avatars.md with rule, sizes, recipes, vectors, alternatives, decisions
  status: pending
- id: links
  content: Point design-system.md and aura-ui-terminal STYLEGUIDE.md at the new rule
  status: pending
- id: changelog
  content: Add the changelog.d fragment named after the branch
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Rule-trace generative avatars

Design a deterministic, grays-only generative avatar style ("rule trace": a tiny 1D cellular automaton run seeded by the member's code) for chat message rows, specify it precisely in the design docs, and render a sample sheet plus the rejected alternatives with a reference script.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Write scripts/avatar_sheet.py: generator, guards, pooling, size ladder, corner asserts, vectors
- [ ] Render docs/avatars/sheet.svg and alternatives.svg; check distinctness in ASCII and tune
- [ ] Write docs/generative-avatars.md with rule, sizes, recipes, vectors, alternatives, decisions
- [ ] Point design-system.md and aura-ui-terminal STYLEGUIDE.md at the new rule
- [ ] Add the changelog.d fragment named after the branch
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## How avatars are drawn today

Both UIs head each group of chat messages with an avatar in the gutter left of the text, and both draw it empty.

- **Desktop** (`crates/surface/aura-desktop/src/chat/header.rs`, `Cursor::avatar`): two solid `Quad`s, a rounded square in `faint` with a rounded square in `background` 1 px inside it. The scene can only draw axis-aligned rectangles, either solid or atlas-masked, with an optional corner radius. It has no strokes, curves or clip masks. The side is `min(2 × line, gutter − cell_w)`, which is 36 px at the default 14 pt, 20 px at the 8 pt minimum and 104 px at the 40 pt maximum, with the radius at 0.22 of the side.
- **Terminal** (`crates/ui/aura-ui-terminal/src/renderer/chat_panel/avatars.rs`): a 4-column by 2-row box of `faint` border glyphs. Using `▀` with a separate foreground and background colour gives a 4 by 4 grid of nearly square pixels, each in its own colour.
- **Inputs available:** `Element::Header { sender, user }` on the desktop and `Heading { sender, user }` in the terminal. `sender` is the member's code (`RUS405`, sometimes with a trailing ` ↩`) or the signed-in user's name (`You` when nobody is signed in), and `user` marks the human. `ChatColors` already has every gray the design needs: `background`, `surface`, `faint`, `muted` and `text`.

Today avatars appear only in message rows, so the smallest real size is 20 px on the desktop and 4×2 cells in the terminal. The spec still covers sizes down to 8 px, in case list rows or mentions use avatars later.

## The chosen style: rule trace

Each member's avatar is the run of a tiny program: an elementary cellular automaton, with the rule and the first row picked by a hash of the member's code. It is drawn on an 8×8 grid of lit "bits", like a micro LED matrix.

The generator, written in exact terms for `docs/generative-avatars.md`:

- **Key:** take `sender`, trim it, strip a trailing `↩` and whitespace, then lowercase ASCII. The human's key is their name.
- **Hash:** seed = `mix64(fnv1a64(key))`. FNV-1a 64 uses offset `0xcbf29ce484222325` and prime `0x100000001b3`. `mix64` is the SplitMix64 finalizer. The words come from a SplitMix64 stream (`state += 0x9e3779b97f4a7c15`, then `mix64(state)`), all arithmetic wrapping. The avalanche makes close codes like RUS404 and RUS405 unrelated.
- **Agent (one word w per attempt):**
  - The rule is `AGENT_RULES[w & 15]` from 18, 22, 30, 45, 54, 57, 60, 73, 90, 105, 110, 126, 150, 154, 169 and 182.
  - The orientation is `(w >> 4) & 3`: time flows down, up, right or left.
  - Row 0 is `(w >> 8) & 0xFF`. 0x00 and 0xFF become 0x18.
  - Seven more rows evolve with wraparound.
- **Tiers per cell:**
  - Bright: lit and newly on (row 0, or off in the row above).
  - Mid: lit and also lit above.
  - Dim: off but lit above, as an afterglow.
  - Ground: everything else.
- **Guards:**
  - The four corner cells are always masked.
  - The lit cells (bright and mid) among the 60 others must number between 14 and 40.
  - An agent's grid must not equal its own mirror image.
  - Otherwise the next word is drawn, up to 8 attempts, and the last attempt is kept.
- **Human:** a symmetric rule from 18, 22, 54, 73, 90, 105, 126, 150 and 182, chosen by `w & 7` from the first eight. Row 0 is 4 bits mirrored, and the orientation is only down or up, so the human's grid is always bilaterally symmetric. The tile is also inverted: a light ground with dark bits. Same grid, same tiers and same frame, so it reads as one family, but the human is set apart at a glance even in the terminal.

Gray tiers come only from theme tokens:

| Role | Agent | Human |
|---|---|---|
| Ground | `surface` | `text` |
| Bright | `text` | `background` |
| Mid | `muted` | `faint` |
| Dim | `faint` | `muted` |
| Border (1 px) | `faint` | `faint` |

In night mode an agent is light bits on #242424, and the human is a #f2f2f2 card with #191919 bits. Day mode turns both over by itself, because the tokens do.

## Behaviour at each size

The gutter is `pad = max(2, round(side/18))`.

| Side | Grid | Pitch | Lit square | Notes |
|---|---|---|---|---|
| 28 px and up (11 pt and up) | 8×8 | `floor((side − 2·pad)/8)` | pitch minus `floor(pitch/4)` | Corners masked; 36 px gives pitch 4 and a 3 px bit |
| 16 to 27 px | 4×4 pooled | `floor((side − 4)/4)` | same rule | 20 px gives pitch 4 |
| 8 to 15 px | 4×4 pooled, no border | `floor(side/4)` | no gap | |
| under 8 px | solid | none | none | Filled with the pooled grid's strongest tier |
| Terminal 4×2 cells | 4×4 pooled | half cells | `▀`, fg is the top pixel, bg the bottom | Replaces the border-glyph box |

The grid is centred, with `offset = floor((side − n·pitch)/2)`.

Pooling 2×2 to 1 works like this:

- With two or more lit cells, the pooled cell takes the highest tier in the block.
- With exactly one lit cell, it is mid.
- With no lit cells but some dim ones, it is dim.
- Otherwise it is ground.

Pooling keeps the human's symmetry and inverted tone.

The reference script checks that every lit pixel at every listed size falls inside the inner rounded square, since quads cannot be clipped.

## The alternatives, and why each was rejected

The doc and an `alternatives.svg` render show each of these for four members:

- **Mirrored identicon (5×5):** legible but it is GitHub's look, with nothing computational in it. It survives only as the human's symmetry.
- **Ordered (Bayer) dither:** averages to flat gray at 20 px and in the terminal's 4×4, so members blur together.
- **Glyph matrix:** needs text inside the avatar, which is mush below about 8 px, competes with the name beside it and does not fit 4×2 cells.
- **Signal or wave trace:** curves become pixel staircases (the scene has no strokes), and at 20 px every trace looks like the same squiggle.
- **Plotter lines (Lissajous):** lovely at 104 px, unreadable under 36 px, needs anti-aliased strokes and reads as hand-drawn rather than computed.
- **Truchet tiles:** arcs need masks, and the result is decorative noise when small.
- **Game of Life snapshot:** random 8×8 soups die or blob, and a snapshot does not read as a trace.

## Deliverables

- `repos/aura-harness/scripts/avatar_sheet.py` uses only the Python standard library. It is the reference generator and renders the two SVGs. With `--vectors` it prints the 8×8 tier grids for a few keys, so a Rust build can assert against them.
- `repos/aura-harness/docs/avatars/sheet.svg` shows night and day panels. The members are COO2, ENG25, RUS404, RUS405, RUS384, RUS199, RUS352, UDE1, AGE1325, RE36, CO1 and WK1, plus the human n3o. The sizes are 104, 52, 36, 28, 20 and 16 px plus a terminal 4×2 mock, and there is a chat-row mock at 36 px.
- `repos/aura-harness/docs/avatars/alternatives.svg` shows the rejected styles.
- `repos/aura-harness/docs/generative-avatars.md` holds the full generator rule, the size ladder, the desktop quad recipe (border quad, ground quad radius−1, one unrounded solid quad per bit) and the terminal half-block recipe. It also has the test vectors, the alternatives and a Decisions section.
- `docs/design-system.md` (the Message row entry and a Decisions bullet) and `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (Message rows) point to the new doc. They say the box holds the rule trace once built and stays empty until then, so the docs do not claim code that is not there yet.
- `repos/aura-harness/changelog.d/<branch>.md` gets an Added entry.

No Rust code changes in this task. Building the avatars in `chat/header.rs` and `avatars.rs` is the next step for an engineer.

## Decisions

- **Key:** the hash uses the displayed code or name, lowercased, because that is all the header carries and it is stable per member. The cost is that "You" looks the same for every user who is not signed in.
- **Human tone:** the human is inverted (a light card). If the user finds it too loud, the fallback is a `muted` ground.
- **Rule list:** the rule list may be adjusted while rendering if a rule keeps failing the density guard. The final lists are the ones recorded in the doc and the script.

## What could go wrong

- Textures at 8×8 could read as similar noise. While rendering, the script prints the minimum pairwise Hamming distance of the 4×4 pooled grids across the sample members. If two are close, the rule list or the tiers get tuned before shipping.
- I cannot view the SVG directly, so I will check the grids as ASCII output and through the script's geometry asserts.
