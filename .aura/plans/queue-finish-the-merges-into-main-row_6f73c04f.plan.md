---
name: 'QUEUE: finish the Merges into main row'
overview: Make QUEUE's "Merges into main" row a 27 px list row with the first date header directly under it on the desktop. Move Hold/Resume and Clear onto it as icon buttons, and show BROKEN and the hold as status on the row, so nothing sits between the row and the first day.
created_at: 2026-12-04T07:11:14Z
author: 51b4d6eda8504aa427578f314bdb14da356a23fafd28363ba53706da99a17065
model: claude/claude-opus-5-5
machine: aura-rus341-51b4
todos:
- id: branch
  content: git_start_task from my queued branch (origin/aura/queue-view-merges-into-main-as-a-list-it-rus341)
  status: pending
- id: icons
  content: Add Icon::Pause, Icon::Play, Icon::TrashCan (appended), regenerate carbon.rs via gen_carbon_icons.mjs, icon tests
  status: pending
- id: led-band
  content: ListBand.lead + with_lead, ListPitch::fit_led, App::list_items_led; remove rows_for/list_span; list_bands tests
  status: pending
- id: desktop-pitch
  content: Desktop RowPitch honours lead (top/row_at/height), is_flat and same_bands; bands unit tests
  status: pending
- id: target-row
  content: 'target.rs TargetRow: item + broken status + Hold/Resume and Clear icon buttons with links and hover'
  status: pending
- id: queue-layout
  content: 'list.rs: target + day list in one led band and one PaneView; drop head_doc; empty queue as a list with note lines'
  status: pending
- id: tests
  content: Update and add aura-ui-terminal and aura-desktop tests (row height, buttons, BROKEN, held, clear)
  status: pending
- id: docs
  content: STYLEGUIDE.md QUEUE paragraph, design-system.md led band, module docs, changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests for aura-ui/aura-ui-terminal/aura-desktop, file size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# QUEUE: finish the Merges into main row

Make QUEUE's "Merges into main" row a 27 px list row with the first date header directly under it on the desktop. Move Hold/Resume and Clear onto it as icon buttons, and show BROKEN and the hold as status on the row, so nothing sits between the row and the first day.

## Todos

- [ ] git_start_task from my queued branch (origin/aura/queue-view-merges-into-main-as-a-list-it-rus341)
- [ ] Add Icon::Pause, Icon::Play, Icon::TrashCan (appended), regenerate carbon.rs via gen_carbon_icons.mjs, icon tests
- [ ] ListBand.lead + with_lead, ListPitch::fit_led, App::list_items_led; remove rows_for/list_span; list_bands tests
- [ ] Desktop RowPitch honours lead (top/row_at/height), is_flat and same_bands; bands unit tests
- [ ] target.rs TargetRow: item + broken status + Hold/Resume and Clear icon buttons with links and hover
- [ ] list.rs: target + day list in one led band and one PaneView; drop head_doc; empty queue as a list with note lines
- [ ] Update and add aura-ui-terminal and aura-desktop tests (row height, buttons, BROKEN, held, clear)
- [ ] STYLEGUIDE.md QUEUE paragraph, design-system.md led band, module docs, changelog.d entry
- [ ] fmt, clippy -D warnings, tests for aura-ui/aura-ui-terminal/aura-desktop, file size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

My first change (still queued as `aura/queue-view-merges-into-main-as-a-list-it-rus341`, head `4690df0`) draws `Merges into main` as a one-item list in a band of its own. It takes two whole grid rows (`ListPitch::rows_for`), so the desktop stretches it to 36 px. Under it the head document (`head_doc` in `renderer/channel_queue/mod.rs`) still has, when they apply: BROKEN, `Held by …`, Hold/Resume, `History cleared by …` and `Clear the history`. Then comes the day list in its own band (`Body::items`, 4-row items, 20 px a line at the desktop's 18/9 pitch).

The desktop places every row of a band through one type, `RowPitch` (`aura-desktop/src/paint/bands/pitch.rs`): `top`, `row_at`, `height`, `metrics` and `key`. All of a band's drawn rows share one height. Bands cover whole grid rows, so a lone 27 px row can't end mid-row with the next band starting right under it.

I'm building on top of my queued branch, because this work needs its changes. `git_start_task` will start from `origin/aura/queue-view-merges-into-main-as-a-list-it-rus341`. If that entry lands first, the new branch simply carries fewer commits. RUS330's branch hasn't landed. I build on main as it is and use `Button` icon-only content, which their branch marks and paints as the 23 px `icon_button_side` square without any change from me.

## Row height: a led band (scoped desktop change)

The target row and the day list become **one band** whose first drawn row has its own height (the lead):

- `ListBand` (`aura-ui-terminal/src/app/list_bands.rs`) gains `pub lead: u16`, the pixels of its first drawn row, with `0` meaning none. `ListBand::new` sets 0, and `with_lead(px)` sets it. Every existing band keeps `lead == 0`.
- `ListPitch::fit_led(rows, item_rows)` gives the list rows that fit under a one-row lead: `(rows·cell − tall(1)) / (tall(item_rows)·item_rows)` whole items, at least one, at most `rows − 1`. At the grid's pitch it is `rows − 1`.
- `App::list_items_led(panel, rows, item_rows) -> Rect` returns the list's rows under the lead row. At a taller pitch it records one band over all of `rows` with `shown = 1 + fit`, `tall = tall(item_rows)` and `lead = tall(1)` (27 px). In a terminal it records nothing.
- `RowPitch::of` reads the lead. The first row is `lead` pixels and is never stretched. The other drawn rows share what is left of the span (`(span − lead)/(shown − 1)` when they don't fill it, else `tall`). `top`, `row_at` and `height` count the lead row first. With `lead == 0` every formula is the one used today, so no other list block moves. `is_flat` is false for a led band. `same_bands` in `shell/pointer/fold.rs` compares `lead` too.

QUEUE's list path (`channel_queue/list.rs`) then draws the target row on the band's first grid row and the day list from the next. Both go in **one** `PaneView` whose `ListView` starts with the target's line, because the desktop paints a band from the view whose rows start on the band's first row (`PanelList::holds`). On the desktop the target row is 27 px and the first date header starts right at its bottom. In a terminal the header is on the next row, as now.

The empty queue (target known, no merges) has no date header. It is drawn as one ordinary single-line list (`Body::list`): the target item, then the note's lines (`History cleared by …` after a clear, then "No merges yet. Every push …", wrapped and muted). The target row is 27 px there too. A queue with no known target keeps today's note document. `ListPitch::rows_for` / `App::list_span` from the first change become unused and are removed. The separate one-row band goes away.

## What moves onto the row

`channel_queue/target.rs` builds the row (`TargetRow`): a `ListItem` laid out as wide as leaves the trailing pieces, as `ListItem::name_line` does for a `RowEnd::Button`. Then come, flush to the right border:

- **Status when broken:** `broken` in `theme.colors.error`, with the item's icon a `StatusDot::Failed` (red `●`). When the target isn't broken the icon column stays blank.
- **Hold or Resume:** an icon-only `Button` (`ButtonContent::Icon`, `ButtonSize::Small`) that opens the same `queue_action_url("hold" | "resume")` the labelled button did. Its icon is a new `Icon::Pause` while running and `Icon::Play` while held.
- **Clear:** shown only while there is history to clear (`queue.has_history()`). It is a new `Icon::TrashCan` icon button opening `queue_action_url(CLEAR_HISTORY)`, so the app still asks `y` to confirm.
- **Details:** the item's muted detail says `held by <who>` while held, and the broken reason (`queue.broken`) after it, joined with ` · `, cut to fit.

The buttons are QUEUE links (`QueueLink::Line(0..)`) on their own columns, recorded with the entries' links, and lit while hovered (`look.hovered_link`). The head document's lines in the list state go away entirely (`head_doc`, `hold_lines`, `history_lines`'s list use). `History cleared by …` stays only in the empty state's note. `buttons.rs`'s `add_button` stays for the entry detail.

**New icons** (`aura-ui/src/icon/mod.rs`), appended to `Icon::ALL` so no codepoint moves:

| Icon | Carbon name | Codepoint | Terminal fallback |
|---|---|---|---|
| `Pause` | `pause` | U+10F020 | `⏸` |
| `Play` | `play` | U+10F021 | `▶` |
| `TrashCan` | `trash-can` | U+10F022 | `⌫` |

All three fallbacks are one column wide. The path data comes from running `scripts/gen_carbon_icons.mjs` with the three names added (it fetches the pinned `@carbon/icons` 11.92.0, and the network is reachable). `assets/carbon/NOTICE.md` gets them added if it lists icons.

**Terminal:** the row reads `   Merges into main  held by COO2   broken ⏸ ⌫` in the shared icon glyphs every other icon button uses. Clicks and hover work through the same links as before.

## Docs and changelog

- `STYLEGUIDE.md`'s QUEUE paragraph records the choice: the row, its buttons, BROKEN and held as status, the date header directly under it, and the led band.
- `docs/design-system.md` gets a line on led bands.
- The module docs of `channel_queue/{mod,list,target,buttons,history}.rs` and `app/apps/channels/queue.rs` are updated.
- New entry `changelog.d/<new branch>.md`.

## Tests

- **`app/list_bands/tests.rs`:** a table test for `fit_led` covering the default pitch and the desktop with 1, 2 and 4 rows. `list_items_led` records one band (`shown`, `tall`, `lead == 27`) in the desktop pitch and nothing in a terminal.
- **`aura-desktop` `paint/bands/tests.rs`:** a led band's row 0 spans exactly the lead (27 px), and row 1 starts there. A band with `lead == 0` places its rows exactly as before (`band_row_span`). `row_at` maps back through the lead.
- **`aura-desktop` `shell/snapshot/panel_rest.rs`:** QUEUE still paints from its view both ways (`queue_paints_from_its_view`, `queue_days_fold_on_a_click_in_the_window`). A new test checks that the painted target row is 27 px and the first date header starts at its bottom.
- **`renderer/tests/channel_queue_head.rs`** (rewritten):
  - The name is in the titles' column, and the first date header is on the row right under it.
  - The Hold icon is at the right end, and a click sends `hold`. Held, it shows Play and `held by COO2`, and a click sends `resume`.
  - Clear shows only with history, and a click asks to confirm.
  - Broken: a red dot and `broken` in `error`, with the reason in the detail.
  - The desktop pitch gives one band with a 27 px lead.
- **Existing tests updated:** `channel_queue.rs`, `channel_queue_actions.rs`, `channel_queue_clear.rs`, `channel_queue_links.rs`, `list_padding.rs` (target row `Some(ONE_LINE)` and no head document), `side_panel_design.rs`, plus the icon tests in `aura-ui`.

## Checks

From `repos/aura-harness`, run:

- `cargo fmt --all`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`. If the queue warns of a conflict (RUS330's `view/item.rs`/button work, or others in `channel_queue/`), pull main, resolve, re-run the checks and ship again.
