---
name: Programmed agent panels in the chat's text column
overview: Draw the merge runner's panel and the supervisor's (any programmed instance's) panel in the same text column as an agent's chat, so their content gets the same left and right padding instead of the narrow two-column panel padding.
created_at: 2026-12-05T23:58:28Z
author: 24979513f4a6dba4d0e9b50dd9426d358275398533163c9dff103b03d6c206b8
model: claude/claude-opus-5-5
machine: aura-rus509-2497
todos:
- id: start
  content: Start a fresh branch with git_start_task (programmed panels chat padding)
  status: pending
- id: helper
  content: Move plan_doc's text_column into chat_panel/text_area.rs as chat_text_column and use it from draw_plan
  status: pending
- id: detail
  content: Draw MergeRunner and Instance detail views in chat_text_column in renderer/detail/mod.rs and report it as the chat rows
  status: pending
- id: test
  content: Add a programmed_agents.rs test that both panels' rows match the chat's text column at width 200
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests and the file size check; fix any wrap-sensitive tests
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# Programmed agent panels in the chat's text column

Draw the merge runner's panel and the supervisor's (any programmed instance's) panel in the same text column as an agent's chat, so their content gets the same left and right padding instead of the narrow two-column panel padding.

## Todos

- [ ] Start a fresh branch with git_start_task (programmed panels chat padding)
- [ ] Move plan_doc's text_column into chat_panel/text_area.rs as chat_text_column and use it from draw_plan
- [ ] Draw MergeRunner and Instance detail views in chat_text_column in renderer/detail/mod.rs and report it as the chat rows
- [ ] Add a programmed_agents.rs test that both panels' rows match the chat's text column at width 200
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests and the file size check; fix any wrap-sensitive tests
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## How it works today

Opening a regular agent shows its chat, whose text sits in the chat's text column: `terminal_text_area` in `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/chat_panel/text_area.rs` insets the body, caps it at 110 columns, gives up 17% more and centers it, so there is wide, equal padding on both sides.

Opening `merge-runner` (`DetailView::MergeRunner`) or `supervisor` (`DetailView::Instance`) draws a detail view over the chat instead. `render_detail_view` in `renderer/detail/mod.rs` lays every detail view out in `pad_sides(body_block(..).inner(area))`, which keeps only two blank columns per side. That is why their content runs almost border to border while other agents' content is inset.

The plan view already solved this. `renderer/plan_doc/mod.rs` has a private `text_column(panel, rows, hosted, theme)` that maps the detail rows onto the chat's text column, and `draw_text_view` then reports that column to `apply_drawn` so selection, drag scrolling and the scrollbar follow it. The agent chat's avatar gutter sits at the left of that same column, so the plan's text starts where the chat's avatars do and ends where the chat's text ends. The programmed panels have no avatars either, so they should use the same column.

## The change

- Move `text_column` from `plan_doc/mod.rs` into `chat_panel/text_area.rs` as `chat_text_column(panel, rows, hosted, theme) -> Rect`, documented as the columns of a view's rows that the chat's text takes. Re-export it from `chat_panel/mod.rs` next to `terminal_text_area`, and have `draw_plan` call it, so the plan keeps its behavior.
- In `renderer/detail/mod.rs`, in `draw_text_view`'s fallback branch (where `draw_record` is called), narrow `rows` to `chat_text_column(area, rows, hosted, theme)` when the open view is `DetailView::MergeRunner(_)` or `DetailView::Instance(_)`, pass that to `draw_record`, and set `text` to it so `apply_drawn` records the column as the chat rows. A small helper such as `fn sits_in_chat_column(view: Option<&DetailView>) -> bool` keeps the branch readable.
- `runner_lines` and `instance_lines` already lay out at `rows.width`, and the runner output wraps at the source's width, so they follow the narrower column with no other change. The scrollbar stays on the panel's right border because `render_scrollbar` takes the panel for its x.

Records, files, processes, threads, plans and the merge entry panel keep their current layout; only the two programmed agents' panels change, as asked. The desktop app paints these panels from the terminal grid, so it picks up the same padding.

## Tests

- Add a test to `renderer/tests/programmed_agents.rs` that renders at width 200 (so the 110-column cap and centering show), notes `app.areas.chat_text`, then opens the supervisor's panel and the merge runner's panel in turn and checks `app.areas.chat_rows` starts at the chat column's left (or the avatar gutter's left, as the plan test allows) and ends at its right edge. It fails today because the panels use only `pad_sides`.
- Existing tests in `renderer/tests/programmed_agents.rs`, `renderer/tests/merge_runner.rs`, `renderer/tests/merge_entry_*`, `renderer/plan_doc/tests.rs` and `aura-desktop`'s programmed snapshot and input slide tests must still pass. A narrower column can wrap a line some test searches for whole; if one does, render that test wider rather than weakening the assertion.

## Checks and shipping

Run `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `cargo clippy --workspace --all-targets -- -D warnings` from `repos/aura-harness`, plus `cargo fmt` and `bash scripts/check_file_size.sh`. Add `repos/aura-harness/changelog.d/<branch tail>.md` saying the merge runner's and the supervisor's panels now keep the chat's side padding, then ship with `git_ship`.
