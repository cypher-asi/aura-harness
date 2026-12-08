---
name: 'Member card: full title, mixed fonts'
overview: Wrap the member card's task title in full instead of cutting it, and mark the card's prose (title, description, todo texts) as content-face text so the desktop sets it in the proportional face while the header, meta lines and facts stay monospace.
created_at: 2026-12-06T03:32:33Z
author: 1a51f6ff30fb8846e36d9f87e40103a3026b1e79cd55f4b120b752da97f35111
model: claude/claude-opus-5-5
machine: aura-rus567-1a51
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: wrap-title
  content: Wrap the card's title in full with a hanging indent after the done mark (renderer/member_card.rs)
  status: pending
- id: content-face
  content: Mark title, description and todo text with the content face; leave header, meta and facts unmarked
  status: pending
- id: tests
  content: 'Add renderer/tests/member_card_title.rs: wrapping, done indent, styles, overlay content runs, golden'
  status: pending
- id: desktop-test
  content: Add a desktop test in shell/snapshot/member_card.rs for the long title and content runs
  status: pending
- id: docs
  content: Update module docs, design-system.md, STYLEGUIDE.md and add the changelog entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests, file size check; re-record only affected goldens
  status: pending
- id: ship
  content: Ship with git_ship
  status: pending
---

# Member card: full title, mixed fonts

Wrap the member card's task title in full instead of cutting it, and mark the card's prose (title, description, todo texts) as content-face text so the desktop sets it in the proportional face while the header, meta lines and facts stay monospace.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Wrap the card's title in full with a hanging indent after the done mark (renderer/member_card.rs)
- [ ] Mark title, description and todo text with the content face; leave header, meta and facts unmarked
- [ ] Add renderer/tests/member_card_title.rs: wrapping, done indent, styles, overlay content runs, golden
- [ ] Add a desktop test in shell/snapshot/member_card.rs for the long title and content runs
- [ ] Update module docs, design-system.md, STYLEGUIDE.md and add the changelog entry
- [ ] Run fmt, clippy -D warnings, crate tests, file size check; re-record only affected goldens
- [ ] Ship with git_ship

<!-- end of generated header: edit below -->

## How the card is drawn today

The member card is built once in the terminal UI, `crates/ui/aura-ui-terminal/src/renderer/member_card.rs` (`card_lines`), and drawn in the hover card popup and in the `MEMBER` dialog (`renderer/modals/member_card.rs` reuses `card_lines`). The desktop does not draw the card itself: it paints the terminal UI's cells. Popups are lifted into an overlay (`app/overlay.rs`), and any cell whose style carries `CONTENT_MARK` becomes a `ContentRun` that the desktop paints in the proportional face (`aura-desktop/src/paint/overlay.rs`, `paint/brush`), bold and italic kept. Unmarked cells stay on the grid in the monospace face. The dialog's cells go through the frame's own content runs the same way.

Today every span in the card is unmarked, so the whole card is monospace, and `title_line` cuts the title with `truncate_line`, which is why "Release feed: classify landings with an LLM." ends at the card's edge.

All paths below are under `repos/aura-harness/`.

## Change 1: the full title, wrapped

In `renderer/member_card.rs`, replace `title_line` with `title_lines`, which wraps the trimmed title with the existing `components::wrap_title` at the card's inner width and `usize::MAX` rows, so it is never cut and never ends in `…`. A finished task keeps its green `DONE_MARK` and a space on the first row; the following rows start with the same number of blanks, so wrapped lines hang under the title's first word. `task_lines` extends with these rows. The card is already as tall as its lines (`hover_card::height_of`), and the dialog already scrolls, so both grow to fit. The terminal UI gets the same wrapping, since it uses the same code.

## Change 2: prose in the content face, data in the terminal face

Only styles change, using the existing design-system helpers from `aura_ui_widgets::components`. Colours stay what they are today, so the terminal looks the same apart from the wrapping.

| Element | Style after the change | Face on the desktop |
|---|---|---|
| Task title | `chat_content(theme)` plus bold (the `text` gray, as today) | proportional, bold |
| Description | `list_secondary(theme)` (the content face's second tier, the same gray as `muted` in every theme) | proportional |
| Todo text | `chat_content(theme).patch(todo_style(..))` (still `text`, still struck through when cancelled) | proportional |
| Code and kind header, `Todos · N of M done` / `No todos`, `+N more`, queue line, `No task`, facts labels and values, `✓` / todo markers | unchanged, unmarked | monospace |

Judgement calls, to state in the report: `No task` stays monospace with the other placeholders (`No todos`, `Nothing queued`), since it is a meta line, not prose. The todo markers and the done mark stay on the grid, so they line up as icons. `terminal_text` is not applied to the data: it only matters inside chat prose rows and would recolour the facts to `secondary`; unmarked cells already get the monospace face.

Update the module docs in `renderer/member_card.rs` and `crates/ui/aura-ui/src/member_card/mod.rs` ("the desktop shows those cells") to say which parts are set in the content face and that the title wraps in full.

## Tests and goldens

- A new module, `renderer/tests/member_card_title.rs` (registered in `renderer/tests/mod.rs`; its name falls under the watched `renderer::tests::member_card` prefix), with these tests:
  - A long title ("Release feed: classify landings with an LLM, ...") wraps across several rows of `card_lines` at the hover card's width. The rows join back to the whole title, each fits the width, and none has `…`.
  - A finished long title starts with `✓ ` and its later rows are indented under the first word.
  - Styles: the title, description and todo-text spans carry `CONTENT_MARK` (the title bold). The header, todos heading, queue line, markers and fact lines do not.
  - With the pointer on a long-titled member's code, the rendered card shows every word. `app.overlay().content_runs()` covers the title rows and not the `Model` or `Todos ·` rows. The hovered screen is recorded as a golden with `crate::golden_tests::check_in("popups", ...)`.
- In the desktop, `crates/surface/aura-desktop/src/shell/snapshot/member_card.rs` gets one test. A worker with a long title shows its last words on the grid with no `…`. The tab's overlay content runs include the title's rows and leave out the facts' rows.
- Run the crate tests normally first. Re-record only goldens that fail because of this change, by running those tests with `AURA_UPDATE_GOLDENS=1`. Do not regenerate the whole folder. The existing member card goldens hold first screens, before the card opens, so they should stay unchanged.

## Docs and changelog

- `docs/design-system.md`, the `MemberCard` entry: the title is wrapped in full in bold; the title, description and todo texts are in the content face; the header, meta lines and facts are in the terminal face.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the member card paragraph: the same, plus the hanging indent for a finished title.
- Add a changelog entry at `repos/aura-harness/changelog.d/<branch-last-part>.md` with a "##### Changed" section, in the format the folder already uses.

## Checks and shipping

From `repos/aura-harness`, run these, then `git_ship`:

- `cargo fmt --all`
- `cargo clippy -p aura-ui-terminal -p aura-desktop -p aura-ui --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop member_card`
- `cargo test -p aura-ui member_card`
- `bash scripts/check_file_size.sh`

## What could go wrong

- Bold proportional capitals can set slightly wider than their cells. Rows are wrapped by cell width, and proportional text is usually narrower, so a row rarely overflows; the run's trailing blank cells give some room.
- On a very short screen, a tall title pushes the facts past the bottom of the hover card, which already truncates to the screen's height. The dialog scrolls instead.
