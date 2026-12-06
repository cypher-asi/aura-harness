---
name: 'History jump: brief accent flash'
overview: 'Replace the muted green band a HISTORY jump leaves on its message with a short accent flash that has dark text: it holds for one FOLD, then fades back over one FOLD on the desktop. The terminal gets the same accent with dark text, cleared after the same time. The flash timing comes from a design token built on FOLD, and the docs are updated to describe it.'
created_at: 2026-12-05T01:15:08Z
author: c75c769697a2e90de903f363472c122a4af39413baf763862d0fc159237c8ec5
model: claude/claude-opus-5-5
machine: aura-rus422-c75c
todos:
- id: token
  content: Add JUMP_FLASH and jump_flash_strength (from FOLD) to aura-ui design.rs with unit tests
  status: pending
- id: app
  content: Add ChatFlash to HostedChat, chat_flash_at(now), restart on repeat request, update existing uses
  status: pending
- id: terminal
  content: 'Terminal light_jumped: text_selection accent with ink, no DIM, skip image cells'
  status: pending
- id: desktop
  content: 'Desktop flash: full-accent band faded by strength, glyphs inked toward selected_text, images untouched'
  status: pending
- id: tests
  content: 'Tests: app timing and restart, terminal colours and clear, desktop band, ink, fade and image'
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md, desktop-native-chat.md and add the changelog fragment
  status: pending
- id: ship
  content: Run fmt, clippy, the focused tests and the file-size check, then git_ship
  status: pending
---

# History jump: brief accent flash

Replace the muted green band a HISTORY jump leaves on its message with a short accent flash that has dark text: it holds for one FOLD, then fades back over one FOLD on the desktop. The terminal gets the same accent with dark text, cleared after the same time. The flash timing comes from a design token built on FOLD, and the docs are updated to describe it.

## Todos

- [ ] Add JUMP_FLASH and jump_flash_strength (from FOLD) to aura-ui design.rs with unit tests
- [ ] Add ChatFlash to HostedChat, chat_flash_at(now), restart on repeat request, update existing uses
- [ ] Terminal light_jumped: text_selection accent with ink, no DIM, skip image cells
- [ ] Desktop flash: full-accent band faded by strength, glyphs inked toward selected_text, images untouched
- [ ] Tests: app timing and restart, terminal colours and clear, desktop band, ink, fade and image
- [ ] Update design-system.md, STYLEGUIDE.md, desktop-native-chat.md and add the changelog fragment
- [ ] Run fmt, clippy, the focused tests and the file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

A click on a HISTORY item calls `App::request_chat_jump` (or the typed or member variants). On the next frame, `App::land_chat_jump` in `crates/ui/aura-ui-terminal/src/app/chat_jump.rs` scrolls to the block and stores `flash: Some((key, Instant))`. `chat_flash()` reports the block as lit for the local `FLASH` of 1.2 s. While it is lit, `chat_jumping()` keeps the chat redrawing on every tick through `chat_animating()`.

- **Desktop native chat.** `HostedChat::flash: Option<u64>` is handed over in `app/host_chat.rs`. `ChatPainter::flash` in `crates/surface/aura-desktop/src/chat/paint/marks.rs` draws a rounded accent band at alpha 48 (`FLASH_ALPHA`) under the text. Against the dark background, that reads as the muted green the user dislikes.
- **Terminal.** `light_jumped` in `crates/ui/aura-ui-terminal/src/renderer/chat_panel/rows.rs` paints the block's rows across the body in `selection` with `on_selection` text. That is the gray selected-row fill, not the accent, and it also recolours thumbnail cells.

Both the channel chat and a member's chat go through this same land path, so one change covers both.

## Timing from the design system

The design system already has `FOLD` (150 ms, cubic ease-out via `fold_progress`). Following the brief's "no new values", the flash is built only from it:

- Add `JUMP_FLASH` to `crates/ui/aura-ui/src/design.rs`: two FOLDs (300 ms) in total. The flash holds at full strength for one `FOLD`, then fades out over one `FOLD`.
- Add `jump_flash_strength(since: Duration) -> f32`. It returns 1.0 during the hold, then `1 - fold_progress(since - FOLD)`, and 0 from `JUMP_FLASH` on. Unit tests in that file check the hold, that the fade only goes down, and that the strength is zero at the end.
- **Design call:** 300 ms in total is a "split second" and reuses the fold motion rather than adding a new duration. I'll note this in the report.

## Colours: accent with dark text

The highlight uses the pair that every text selection already uses: `ThemeColors::text_selection()`, which is the accent (`success`) fill with `on_text_selection` ink. On the desktop that is `ChatColors::accent` and `ChatColors::selected_text`. This keeps the jump flash and a text selection looking the same, and it needs no new colour role.

## App side (aura-ui-terminal)

- In `view/chat/mod.rs`, add `pub struct ChatFlash { pub block: u64, pub started: Instant }` with `strength(now) -> f32` that calls the design function. `HostedChat::flash` becomes `Option<ChatFlash>`. It still derives `PartialEq`, which `Instant` satisfies.
- In `chat_jump.rs`, drop the local `FLASH` in favour of `design::JUMP_FLASH`. Add `chat_flash_at(now) -> Option<ChatFlash>`; `chat_flash()` wraps it with `Instant::now()`. `chat_jumping()` keeps using it, so redraws stop on their own when the flash ends.
- **Repeat clicks:** `request_chat_jump` and `request_typed_jump` clear any running flash. `land_chat_jump` already stamps a fresh `Instant`, so a second click on the same item starts again from full strength.
- `host_chat.rs` hands over `flash: self.chat_flash_at(now)`. Update the uses of the old `Option<u64>`: `host_chat/tests.rs:240`, `app/tests/channel_history_plan.rs:212`, `renderer/tests/channel_history.rs`, `aura-desktop/src/chat/scroll/tests.rs:30`, and `rows.rs::layout_rows`, which maps the flash to its block.

## Terminal rendering

`light_jumped` in `rows.rs` changes in three ways:

- It styles the lit rows with the accent fill and the ink from `text_selection()`, and removes `DIM` so the text stays solid.
- It leaves out the cells under the block's thumbnails (`layout.image_hits`, whose columns are measured from `padded.x`), so images keep their colours.
- It still covers the whole row across the body, so the name, timestamp, body text and step or tool lines are all lit.

The terminal does not fade, because cell colours are not reliably blendable. It shows the solid accent for `JUMP_FLASH` and then clears itself when `chat_flash()` turns `None`. The file is 436 lines; if the image skip pushes it past 500, `light_jumped` moves into a new `chat_panel/jump_light.rs`.

## Desktop painting

`ChatPainter::flash` in `marks.rs` takes `canvas.now` and works out `strength` from `ChatFlash`. It then does three things:

- It pushes the band into `drawn.under` in the accent, with alpha `255 * strength`, keeping the current margin and rounding. The band is pushed after the blocks' own fills, so it covers code-box and card fills as well.
- It recolours the `Fill::Mask` glyphs and drawn icons whose centre lies on the band. Each moves from its own colour toward `selected_text` by `strength`, keeping its own alpha. This needs a small blending variant next to `ink_selected` in `chat/select/light.rs`, or a new `ink_toward(over, shades, ink, amount)` that `ink_selected` calls with 1.0.
- It leaves `Fill::Image` and `Fill::Picture` quads (thumbnails and colour emoji) alone, so images are not recoloured.

Because `flash` is now inking glyphs, `mark` in `paint.rs` must call it after the glyphs are in `drawn.over`, which it already does. It should come before `light`, so that a text selection still wins over the flash.

## Tests

- **App** (`chat_jump.rs` tests): a landed jump gives `chat_flash_at(start)` the block at strength 1. At `start + JUMP_FLASH` it gives `None` and `chat_jumping()` is false. A second request and landing on the same block brings the strength back to 1 after the first one had faded part way.
- **Terminal** (`renderer/tests/channel_history.rs`): the existing click test now asserts the message cell's `bg` is the accent and its `fg` is `on_text_selection`. A new test sets the flash past `JUMP_FLASH`, redraws, and asserts the cell is back to its normal colours. A new test clicks the item twice and checks it is lit again after the first flash was aged out.
- **Desktop:** a new `chat/flash_tests.rs`, registered under `#[cfg(test)]` in `chat/mod.rs`. It reuses the `tests::hosted` and `paint` helpers, with a variant that takes `now`. It checks that at the start there is a solid accent quad at full alpha and inked glyphs in `selected_text`. Partway through the fade the band's alpha is between 0 and 255. After `JUMP_FLASH` there is no band and the glyphs are back to their own colours. A message holding an image keeps its `Fill::Image` quad's colour.

## Docs and changelog

- **`docs/design-system.md`:** add the `JUMP_FLASH` and `jump_flash_strength` rows to the tokens table, and a line saying the jump flash uses `text_selection` colours.
- **`crates/ui/aura-ui-terminal/STYLEGUIDE.md`** (around line 740): replace "`selection` on `on_selection` for 1.2 seconds" with the accent and dark-text flash, its hold and fade, the terminal clearing after `JUMP_FLASH`, and that images are not recoloured.
- **`docs/desktop-native-chat.md`** (lines 441–443): describe the accent fill with inked glyphs that fades by `jump_flash_strength`.
- **Changelog:** add `repos/aura-harness/changelog.d/history-jump-brief-accent-flash-rus422.md`.

## What could go wrong

- RUS405 (spacing), RUS416 (images) and RUS418 (avatars) may touch `rows.rs`, `paint.rs` and the chat paint files. I'll keep my edits to `light_jumped` and `marks.rs` small and resolve any conflicts the queue reports.
- On a slow desktop tick the fade may only show a couple of steps. That is acceptable, because the chat fade-in uses the same path.

## Checks

Run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui design`
- `cargo test -p aura-ui-terminal chat_jump channel_history host_chat`
- `cargo test -p aura-desktop chat::`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
