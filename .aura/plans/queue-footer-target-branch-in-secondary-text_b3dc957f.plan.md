---
name: 'QUEUE footer: target branch in secondary text'
overview: Draw the target branch name in QUEUE's docked "Merges into main" footer in the list's secondary text colour (`theme.colors.list_secondary`), leaving "Merges into", the detail, `broken` and the buttons as they are, in both the terminal and the desktop.
created_at: 2026-12-05T21:44:52Z
author: 584806f12450f4a11775f47f9ec291b06074d90fb63608492219e98aa4247cf0
model: claude/claude-opus-5-5
machine: aura-rus495-5848
todos:
- id: branch
  content: git_start_task for the queue footer tweak
  status: pending
- id: tint
  content: Split the target name into its own list_secondary span in channel_queue/target.rs
  status: pending
- id: test
  content: Add the colour test to tests/channel_queue_head.rs
  status: pending
- id: docs
  content: Update target.rs module doc, STYLEGUIDE row bullet, and add changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop queue tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2 once landed
  status: pending
---

# QUEUE footer: target branch in secondary text

Draw the target branch name in QUEUE's docked "Merges into main" footer in the list's secondary text colour (`theme.colors.list_secondary`), leaving "Merges into", the detail, `broken` and the buttons as they are, in both the terminal and the desktop.

## Todos

- [ ] git_start_task for the queue footer tweak
- [ ] Split the target name into its own list_secondary span in channel_queue/target.rs
- [ ] Add the colour test to tests/channel_queue_head.rs
- [ ] Update target.rs module doc, STYLEGUIDE row bullet, and add changelog.d entry
- [ ] Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop queue tests, check_file_size.sh
- [ ] git_ship and report to COO2 once landed

<!-- end of generated header: edit below -->

## How the footer is drawn today

The footer is built in `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/channel_queue/target.rs`. `target_item` makes a shared `ListItem` named `format!("Merges into {target}")`, and `target_row` lays it out with `item.line(...)`, then appends the `broken` label and the icon buttons. The `ListItem` puts the whole name in one span, in the list's first tier (`list_primary`, content face).

Only this one renderer draws the footer. The desktop (`aura-desktop`) paints side panels from the same `ListView` lines (the `same_both_ways` snapshot check in `shell/snapshot/panel_rest.rs` confirms the row is painted from the view). So a colour set on the span shows up in both the terminal and the desktop window, and the desktop needs no code change.

## The change

In `target.rs`, after `item.line(...)` builds the row, split the name span into two:

- `"Merges into "` keeps its current style.
- The rest (the target name, `main`, or a cut `ma…` in a narrow panel) gets the same style patched with `crate::components::list_secondary(theme)`. That style sets `theme.colors.list_secondary` and keeps the content-face mark, so the desktop still sets it in the proportional face and the row's fill stays.

The code adds a `MERGES_INTO` constant (`"Merges into "`), uses it in `target_item`, and adds a small `tint_target(line: &mut Line<'static>, theme: &Theme)`. It finds the span with `strip_prefix(MERGES_INTO)`, with no indexing or slicing, and replaces it with the two spans using `splice`. If the name was cut so short that nothing comes after the prefix, the row is left as it is.

**Decision:** the token is `list_secondary`, not `secondary`. This row is a list item, and in lists the design system's secondary text is `list_secondary`: `as_content` maps `secondary` and `muted` to it anyway, and the `ListItem` detail and headings use it. In the default theme both are #808080.

## Docs

- In the module doc of `target.rs`, say that the branch name is in the list's second tier.
- Add one sentence to the "The row" bullet in `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 1002).
- Write a changelog entry at `repos/aura-harness/changelog.d/<branch-last-part>.md`.

## Tests

Add `test_the_target_branch_is_secondary_text_the_rest_first_tier` to `crates/ui/aura-ui-terminal/src/renderer/tests/channel_queue_head.rs`, which is under 200 lines. It renders `zode_queue()` with `queue_buffer` in `test_theme()` (cyber). It first asserts that `list_primary != list_secondary`, so the test can tell the two apart. Then it checks:

- The `M` of "Merges into main" is `list_primary`.
- The `m` of "main" (`find_cell(&buffer, row, "main")`) is `list_secondary`.

The existing test `test_the_target_row_names_in_the_titles_column_docked_on_the_last_row` still passes, because it checks only the first cell. Without the fix, the new test fails.

## Checks and shipping

Start with `git_start_task`. Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal channel_queue`
- `cargo test -p aura-desktop queue_target`
- `bash scripts/check_file_size.sh`

Then call `git_ship`, which pulls main before queuing. RUS492, RUS493 and RUS494 are working in the UI crates, so the change stays limited to `target.rs`, one test, one STYLEGUIDE sentence and the changelog file.
