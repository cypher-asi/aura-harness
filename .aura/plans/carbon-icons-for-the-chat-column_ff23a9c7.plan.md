---
name: Carbon icons for the chat column
overview: 'Swap the chat column''s remaining hand-picked glyphs (queue panel, bench panel, run log and boot copy, todo drawer, inbox, code block copy, input stop and attach) to `aura_ui::icon::Icon`. Terminals keep today''s fallback glyphs and the desktop fills Carbon outlines. Lands as two merge-queue changes: the non-input sites first, then `renderer/input/` after checking with RUS242.'
created_at: 2026-12-02T20:56:05Z
author: 444f7d0ad0481515f7ef453a6f9d6d7f23044cdafa0234d0d84f0726d4fc015f
model: claude/claude-opus-5-5
machine: aura-rus234-444f
todos:
- id: c1-branch
  content: Start the chat-column branch; merge the Key branch if it hasn't landed
  status: pending
- id: subtract
  content: Add Icon::Subtract (Carbon subtract, fallback —) via the generator, enum and NOTICE
  status: pending
- id: measure
  content: Add icons to Measure; thread hosted into code_block copy_button, chat_hits and boot
  status: pending
- id: swaps
  content: Swap queue_panel, bench_panel, run_log, todo_drawer and inbox glyphs to Icon
  status: pending
- id: desktop
  content: Remove the desktop's sketched ⤢ ⤡ and update the shapes tests
  status: pending
- id: tests1
  content: Update and add hosted-icon tests; run fmt, clippy, tests and file size; ship change 1
  status: pending
- id: input
  content: 'After hearing from RUS242: swap input Stop and Attach, test, ship change 2'
  status: pending
- id: report
  content: Tell RUS237/241/242 the outcome, confirm both landed, report to COO2
  status: pending
---

# Carbon icons for the chat column

Swap the chat column's remaining hand-picked glyphs (queue panel, bench panel, run log and boot copy, todo drawer, inbox, code block copy, input stop and attach) to `aura_ui::icon::Icon`. Terminals keep today's fallback glyphs and the desktop fills Carbon outlines. Lands as two merge-queue changes: the non-input sites first, then `renderer/input/` after checking with RUS242.

## Todos

- [ ] Start the chat-column branch; merge the Key branch if it hasn't landed
- [ ] Add Icon::Subtract (Carbon subtract, fallback —) via the generator, enum and NOTICE
- [ ] Add icons to Measure; thread hosted into code_block copy_button, chat_hits and boot
- [ ] Swap queue_panel, bench_panel, run_log, todo_drawer and inbox glyphs to Icon
- [ ] Remove the desktop's sketched ⤢ ⤡ and update the shapes tests
- [ ] Update and add hosted-icon tests; run fmt, clippy, tests and file size; ship change 1
- [ ] After hearing from RUS242: swap input Stop and Attach, test, ship change 2
- [ ] Tell RUS237/241/242 the outcome, confirm both landed, report to COO2

<!-- end of generated header: edit below -->

## Where things stand

The icon module (`aura_ui::icon::Icon`) and the side-panel and title-bar swaps are on main. `Icon::Key` is in the merge queue (PR 370, index 24, U+10F018). RUS233 handed the chat column back, and RUS242 now owns the chat migration. RUS233's phase 4 (q745) draws the desktop's native code copy button and attachment cards with `icon_in`; this work leaves those files alone.

I checked main for the sites COO2 listed. Two are already gone:

- **The send `→` in `renderer/input/`.** The chat prompt is now `CHAT_PROMPT = "+  "`, the attach button, so nothing draws a send arrow there any more.
- **The `✕` in `aura-ui-widgets` `image_preview`.** Its only `×` is the `1024×768` size text, which is not an icon.

The rest are literals today:

| Site | Glyphs | Icon |
|---|---|---|
| `renderer/queue_panel/mod.rs` | `Send Now ⏎`, `✎`, `✕`, toggle `+`/`—` | `Send`, `Edit`, `Close`, `Add`/new `Subtract` |
| `renderer/bench_panel/mod.rs` | tab ` ×`, toggle `+`/`—` | `Close`, `Add`/`Subtract` |
| `renderer/run_log/mod.rs`, `renderer/boot/` | `⧉ Copy log` | `Copy` |
| `renderer/todo_drawer/mod.rs` | `⤢` `⤡`, toggle `+`/`—` | `Maximize`, `Restore`, `Add`/`Subtract` |
| `renderer/chat_lines/group.rs` | `✉ ` | `Inbox` |
| `aura-ui-widgets` `code_block` | ` ⧉ Copy ` | `Copy` |
| `renderer/input/` | `■ Stop`, attach `+` | `Stop`, `Attach` |

The `—` (fold) half of the three toggles has no icon yet, so I'll add `Icon::Subtract` (Carbon `subtract`, fallback `—`).

## How each glyph is chosen

Every site writes `app.icon(Icon::X)`, or `Icon::X.glyph(hosted)` where only the flag is at hand. A terminal shows exactly what it shows today, with one exception: Send Now takes `Icon::Send`'s fallback `→` instead of `⏎`. That keeps one fallback per icon rather than a second glyph for the same meaning. The hosted string always has the fallback's width, so every layout constant (`ACTIONS_WIDTH`, button rects, `display_width` of the labels) stays valid. On the desktop each icon fills its cell and the next. Every site already has a space or pad after the glyph, and Carbon's built-in margin keeps the outline clear of the text that follows (for example the `C` of Copy).

The constants that are now literals (`SEND_NOW`, `EDIT`, `REMOVE`, `COPY_BUTTON`, `MAXIMIZE_GLYPH`, `INBOX_PROMPT`, `STOP_LABEL`) become small functions of `hosted`. A label such as `" ⧉ Copy log "` becomes `format!(" {} Copy log ", Icon::Copy.glyph(hosted))`.

**Chat lines and code blocks have no `App`.** They are laid out through `Measure`, which every chat-line function already takes, and which is built from the app in three places (`chat_panel/mod.rs`, `chat_panel/rows.rs`, `plan_doc/mod.rs`) plus `bench.rs`. Measure gains an `icons: bool` that those constructors fill from `app.host_icons()`; `Measure::GRID` keeps it false. That reaches `inbox_lines` and `render_code_segment`. `CodeBlock::render_copyable` gains a `hosted` argument, and the widgets' `COPY_BUTTON` const becomes `copy_button(hosted) -> String`. `app/chat_hits.rs`, which confirms a code copy button by comparing the drawn cells to `COPY_BUTTON`, compares to `copy_button(self.host_icons())` instead. The boot console uses the same helper.

## Change 1: everything but the input

- Add `Icon::Subtract` through `scripts/gen_carbon_icons.mjs`, the `Icon` match arms and `NOTICE.md`. It is appended last, with the codepoint after whatever is last on main when I ship. If Key hasn't landed yet, I merge `aura/carbon-key-icon-rus234` into the branch first so the indices line up.
- Swap the queue panel, bench panel, run log, boot console, todo drawer, inbox and code block sites above.
- On the desktop, delete the sketched `⤢` `⤡` (`diagonal_arrows` in `shapes/sketch.rs`, the two entries in `is_sketched`, and the two characters in the `shapes/tests.rs` list). Nothing reaches the desktop's cells with them any more: the header bars are host chrome, and the todo drawer now writes the hosted codepoints.
- Tests:
  - Update the queue panel's expected `Send Now ⏎` to `→`.
  - Add one test per area showing that with `set_host_icons(true)` the row holds the hosted codepoint at the same column as the fallback (queue actions, bench close, todo maximize, inbox prompt, code block copy).
  - A chat_hits test that a hosted copy button still copies.
- Changelog `changelog.d/carbon-icons-chat-column-rus234.md`, then ship.

## Change 2: the input

RUS242 has been messaged. If phase 9 touches `renderer/input/` and is ahead, I rebase onto it; otherwise I land first and tell it.

- `STOP_LABEL` becomes `stop_label(hosted)`, used by `render_stop_button` and `stop_button_x`.
- The attach button draws `app.icon(Icon::Attach)` in `render_attach_button`. `CHAT_PROMPT` stays `"+  "` for width and comparisons, since the prompt's glyph is drawn separately at the attach cell.
- Add a test that a hosted input shows the Stop and Attach codepoints in the same cells.
- Changelog `changelog.d/carbon-icons-chat-input-rus234.md`, then ship.

## Checks for each change

`cargo fmt --all -- --check`, `cargo clippy -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test` for those four crates, and `bash scripts/check_file_size.sh`. `queue_panel/mod.rs` (383 lines) and `todo_drawer/mod.rs` (371) stay under 500 lines; if a swap pushes one over, its helpers move to a submodule.

## Coordination

- Tell RUS237 (User) and RUS241 (Power) which index Subtract took, so their icons append after it.
- Tell RUS242 when the input change is on main.
