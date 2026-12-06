---
name: Build the rule-trace generative avatars
overview: Put UDE1's rule-trace generator in `aura-ui` as one pure, tested module, then draw it in place of the empty avatar square on the desktop (quads in `chat/header.rs`) and in the terminal (`▀` half blocks in `chat_panel/avatars.rs`), with tests that check every size step against the doc's test grids. Ship only after UDE1's design branch has landed on main.
created_at: 2026-12-05T00:59:00Z
author: ba4585e24079ea7f765691a5bd75c5ed67c89b53ad1b299df731a28133cbfd6e
model: claude/claude-opus-5-5
machine: aura-rus418-ba45
todos:
- id: base
  content: Merge origin/aura/generative-avatar-style-2-ude1 into the branch and run avatar_sheet.py --vectors
  status: pending
- id: generator
  content: Add aura-ui avatar module (trace, layout, shades, vectors) with vector, guard, symmetry and geometry tests
  status: pending
- id: desktop
  content: 'Desktop: draw the trace as quads in chat/header (avatar.rs) and replace the empty-square test'
  status: pending
- id: terminal
  content: 'Terminal: carry Avatar through header/visible/below and paint ▀ half blocks; update tests that matched ╭'
  status: pending
- id: docs
  content: Update generative-avatars.md, design-system.md, STYLEGUIDE.md and add the changelog fragment
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests for aura-ui/terminal/desktop and the file size check
  status: pending
- id: ship
  content: Wait for UDE1's commit on origin/main, then git_ship and report to COO2
  status: pending
---

# Build the rule-trace generative avatars

Put UDE1's rule-trace generator in `aura-ui` as one pure, tested module, then draw it in place of the empty avatar square on the desktop (quads in `chat/header.rs`) and in the terminal (`▀` half blocks in `chat_panel/avatars.rs`), with tests that check every size step against the doc's test grids. Ship only after UDE1's design branch has landed on main.

## Todos

- [ ] Merge origin/aura/generative-avatar-style-2-ude1 into the branch and run avatar_sheet.py --vectors
- [ ] Add aura-ui avatar module (trace, layout, shades, vectors) with vector, guard, symmetry and geometry tests
- [ ] Desktop: draw the trace as quads in chat/header (avatar.rs) and replace the empty-square test
- [ ] Terminal: carry Avatar through header/visible/below and paint ▀ half blocks; update tests that matched ╭
- [ ] Update generative-avatars.md, design-system.md, STYLEGUIDE.md and add the changelog fragment
- [ ] Run fmt, clippy -D warnings, tests for aura-ui/terminal/desktop and the file size check
- [ ] Wait for UDE1's commit on origin/main, then git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

Both UIs still draw an empty placeholder next to each message group's header. On the desktop, `Cursor::avatar` in `crates/surface/aura-desktop/src/chat/header.rs` draws a faint rounded border with a `background` fill. In the terminal, `paint_avatars` in `crates/ui/aura-ui-terminal/src/renderer/chat_panel/avatars.rs` draws a `╭──╮ / ╰──╯` box. Avatars only appear in message rows. The member panel has no avatar square today (the doc says the same), so the message rows are the only squares to replace: channel chat, member chats and the coordinator's chat, which all use these two code paths.

UDE1's spec (`docs/generative-avatars.md`, plus `scripts/avatar_gen.py` as the reference) is on `origin/aura/generative-avatar-style-2-ude1` (one commit, `8e62b57dcb`), which hasn't reached main yet. My branch `aura/build-generative-avatars-rus418` is fresh off main with nothing on it, so I build on it directly. First I merge UDE1's branch into it, so the doc, the scripts and the doc edits all line up. Only the code and doc edits below are mine.

## One generator, shared by both UIs

The generator is pure data with no colours or pixels, so it goes in `aura-ui` ("renderer-agnostic … shared by the terminal and desktop apps"), as a new module `crates/ui/aura-ui/src/avatar/`. Both front ends already depend on that crate, and it needs no new dependency. The module is split so no file goes over 500 lines:

- `mod.rs` holds the public API. `Tier` is `Ground`, `Dim`, `Mid` or `Bright`, with `symbol()` and `from_symbol()` for the `.-o#` characters. `Avatar::of(sender, human)` returns a `Copy` value holding the 8×8 tier grid and the human flag, with `grid()`, `pooled()` and `is_human()`. `Shade` is `Background`, `Surface`, `Faint`, `Muted` or `Text`. The doc's colour table becomes methods: `Avatar::shade(tier)`, `Avatar::ground()`, `Avatar::solid()`, plus a `BORDER` constant. Each UI then maps a `Shade` to its own theme token, and nothing else.
- `trace.rs` holds the key rule (trim, drop a trailing `↩`, trim, ASCII lowercase), FNV-1a 64, `mix64`, the SplitMix64 word stream, `candidate` (the two rule lists, orientation, first row and the human's mirrored half), the ring automaton, the tiers, the orientation, the corner mask, the guards, the 8 attempts and pooling. All of it uses wrapping `u64`/`u8` arithmetic, written step for step like `avatar_gen.py`.
- `layout.rs` holds the size ladder. `Layout::of(side: u32)` gives the kind (`Full`, `Pooled`, `Bare` or `Solid`), the cell count, pitch, bit, offset, border, radius and inner radius. `Avatar::bits(&Layout)` returns the rectangle and tier of each cell that isn't Ground. A bare tile masks the pooled grid's four corners.
- `vectors.rs` is `#[doc(hidden)] pub` (test data is compiled in, not put behind a feature, as the rules ask). It holds the doc's six test grids (sender, human flag, 8×8 rows, 4×4 rows) so the desktop and terminal tests use the same grids.
- `tests.rs` holds the tests.

**Rounding is done in integers, not `f32`.** The doc says "`round` … (`f32::round`)", but the script rounds in `f64`. With `f32`, `25 × 0.22` comes out as 5.4999… and rounds to 5 where the script gives 6, and the same happens at 75 px. The doc says the script wins when they disagree, so every rounding is exact integer half-away: radius `(side·22 + 50) / 100`, pad `(side + 9) / 18`, gap `(pitch + 2) / 4`. The desktop takes its radii from `Layout`, so there is only one formula.

The doc suggests a small cache by key on the desktop. I'm not adding one. A trace takes at most 8 tries of 64 cells, and the desktop already keeps each painted block, so the header is drawn once per block. The terminal keeps the avatar inside its cached header (below).

## Tests for the generator

These are unit tests in `aura-ui/src/avatar/tests.rs`, all deterministic:

- The six doc test grids. For each one the test checks the key, the FNV value, the seed, the first word, the attempt, the rule, the orientation and row 0. It then checks the 8×8 and pooled grids character by character. That covers `RE36 ↩` for the key rule and the guard rejections that come before attempts 1 and 2.
- Each step of the size ladder against the doc's table: 104, 52, 36, 28, 20 and 16 px; 12 px bare, with the corners Ground; and 6 px solid, with no bits and `muted`/`text` as the solid shade.
- Guards. `passes` rejects a dead trace, a saturated trace, a still life, a grid that's too sparse or too crowded at 8×8 or pooled, and a symmetric agent grid. For the sample codes (RUS/ENG/CO 0–99), every avatar either passes or is on the last attempt.
- Agent and human. Every human tile (n3o, You, user0–99) equals its mirror at 8×8 and pooled, and no agent tile among the sample codes does. The test also checks the shade table: an agent has a `surface` ground with `text` bright, and the human is inverted.
- Geometry. For every side from 1 to 120, for the doc's samples plus the sample codes, the centre of each bit's corner pixel lies inside the ground's rounded square, so no square can draw outside the tile.

## Desktop: quads instead of the empty square

In `chat/header.rs`, `Element::Header`'s `user` flag is passed through (`block.rs` line 205 currently drops it with `..`). The avatar drawing moves to a new `chat/header/avatar.rs` with one pure function. It takes the avatar, the origin (rounded once, so the bits stay on whole pixels), the side and the `ChatColors`, and returns the quads:

- For full and pooled tiles, a `faint` border with the outer radius, then the ground one pixel inside it with the inner radius.
- For bare and solid tiles, one quad over the whole side with the outer radius, in the ground or solid shade.
- One unrounded `Quad::solid` per bit.

There are at most 62 quads, all in `out.under`. `Shade` maps to the `ChatColors` field of the same name.

Tests, in `chat/header/avatar/tests.rs` and `chat/header/tests.rs`:

- `the_avatar_is_an_empty_square_with_a_faint_rounded_border` becomes a test that paints the default 14 pt chat. It checks that `You`'s tile is a 36 px faint border, a 34 px ground in `text`, and bits whose positions and colours match the doc's `You` grid. The agents' tiles have a `surface` ground.
- The pure function is checked against the `RUS404` grid at 36 px (8×8) and 20 px (pooled), against a 12 px bare tile and a 6 px solid fill. For every side from 1 to 120, every quad stays inside the border's square. In both `cyber` and `day`, the only colours used are the five tokens.

## Terminal: half blocks instead of the border box

- `chat_lines/header.rs`: `Header` stores the `Avatar`, computed once in `Header::new` from `heading.sender` and `heading.user`. An accessor `BlockLines::avatar()` sits next to it, in the same file, because `chat_lines/mod.rs` is already 464 lines.
- `visible.rs` / `below.rs` / `rows.rs`: avatar rows carry the avatar, as `(usize, AvatarRow, Avatar)`. `NextRow`'s avatar part becomes `Option<(AvatarRow, Avatar)>`.
- `avatars.rs`: `paint_avatars` writes `▀` in each of the 4 cells. The foreground is pooled row `2·r`, the background is row `2·r + 1`, and Ground uses the ground shade. `Shade` maps to `theme.colors.{background, surface, faint, muted, text}`. The guard against a narrow gutter, the `AvatarRow` enum and the blank after the box stay as they are. The module comment and diagram are updated.

Tests that used `╭` to find the avatar are updated:

- `renderer/tests/chat_headers.rs`: `You`'s box matches the doc's pooled `You` grid, cell by cell (`▀`, fg and bg tokens). A new test adds a post from `RUS404` and checks it against that grid. Another renders in `day` and checks that only the five tokens appear. The "drawn as chrome" test changes to check those tokens.
- `chat_messages.rs` line 339 counts two `▀▀▀▀` boxes and no `╭`. `flush_ends.rs` line 102 and `sent_to_top.rs` lines 100 and 130 look for `▀`.

These two pieces change disjoint files once the `aura-ui` module exists, so they can be built side by side.

## Docs and changelog

- In `docs/generative-avatars.md`, the State line changes to "built", and the `f32::round` note changes to the integer rounding, with the reason.
- `docs/design-system.md` (Message row and the settled question) and `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (the text and the `╭──╮` diagram) change from "to be" to what is now drawn.
- The changelog entry is `repos/aura-harness/changelog.d/build-generative-avatars-rus418.md`.

## Checks and landing

From `repos/aura-harness`, run these (and fix any warning):

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui`, `-p aura-ui-terminal`, `-p aura-desktop`
- `bash scripts/check_file_size.sh`
- `python3 scripts/avatar_sheet.py --vectors`, to confirm the doc's grids are what the script prints.

Before `git_ship`, fetch and check that UDE1's commit is on `origin/main` (`git merge-base --is-ancestor`). If it isn't, wait and check again. If it fails in the queue, tell COO2 and don't ship.

## Decisions

- The generator lives in `aura-ui`, not in either UI crate.
- Rounding is exact integer arithmetic, which matches the script; the doc's `f32::round` disagrees at 25 and 75 px.
- There's no cache by key on the desktop; painted blocks are already kept.
- The member panel gets nothing new, because it has no avatar square today.
- The key, the inverted human tile and the five chat greys follow the doc as written.
